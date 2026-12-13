#!/usr/bin/env python3
"""
garmin_pull.py - pull scheduled cycling workouts from Garmin Connect and
convert each one to plain-text workout shorthand (modeled on intervals.icu).

WHAT IT USES
    python-garminconnect (MIT), an unofficial library that signs in to
    Garmin Connect the same way Garmin's phone app does. It is not a
    Garmin-sanctioned API, so a change on Garmin's side can break it.
    Use it only for your own account.

SETUP (Python 3.12 or newer)
    pip install -U garminconnect

USAGE
    python garmin_pull.py --ftp 250                  # next 7 days
    python garmin_pull.py --ftp 250 --days 14 --out ~/TrainerData/garmin
    python garmin_pull.py --ftp 250 --from-json "garmin_workouts/raw/2026-12-14 SST.json"
        (re-converts a saved workout offline, e.g. after an FTP change)

    --ftp should be the FTP your FasCat account uses, so watt targets
    convert back to the same percentages FasCat wrote. Leave it out to
    keep targets in watts.

LOGIN
    First run asks for your Garmin email, password and MFA code (if MFA is
    on). Your password is never saved. The library saves login tokens in
    ~/.garminconnect/garmin_tokens.json so later runs don't ask again.
    Treat that file like a password; delete it to sign out.

OUTPUT (one pair per scheduled workout)
    <out>/2026-12-14 SST 3x15.txt          shorthand text
    <out>/raw/2026-12-14 SST 3x15.json     Garmin's original workout data
    <out>/raw/_schedule_<start>_<end>.json Garmin's schedule response

SHORTHAND WRITTEN
    Lines starting with # are comments.
    A header line ("Warmup", "Main Set 3x", "Cooldown") starts a block;
    "Nx" on a header repeats the block; a blank line ends it.
    Steps:  - [cue] <duration> <target> [cadence]
      duration  1h5m | 12m | 30s | lap (open-ended, ends on skip/lap)
      target    92% | 88-93%  (of FTP)   250w | 240-260w  (no --ftp)
                Z3 (a Garmin power zone)  freeride (no power target)
      cadence   90rpm | 85-95rpm
"""

from __future__ import annotations

import argparse
import json
import re
import sys
import time
from dataclasses import dataclass, field
from datetime import date, timedelta
from getpass import getpass
from pathlib import Path
from typing import Any

# ---------------------------------------------------------------------------
# Conversion: Garmin workout JSON -> shorthand text (no network needed)
# ---------------------------------------------------------------------------

HEADERS = {"warmup": "Warmup", "cooldown": "Cooldown"}


def _key(d: Any, k: str) -> str:
    """Read a nested type key such as stepType.stepTypeKey safely."""
    return str((d or {}).get(k) or "") if isinstance(d, dict) else ""


def _ordered(steps: list[dict]) -> list[dict]:
    return sorted(steps or [], key=lambda s: s.get("stepOrder") or 0)


def _is_repeat(step: dict) -> bool:
    return step.get("type") == "RepeatGroupDTO" or "workoutSteps" in step


def fmt_duration(seconds: float) -> str:
    total = int(round(seconds))
    h, rem = divmod(total, 3600)
    m, s = divmod(rem, 60)
    out = (f"{h}h" if h else "") + (f"{m}m" if m else "")
    return out + (f"{s}s" if s or not out else "")


def _range(lo: float, hi: float, unit: str) -> str:
    return f"{lo}{unit}" if lo == hi else f"{lo}-{hi}{unit}"


@dataclass
class Converter:
    ftp: float | None
    notes: list[str] = field(default_factory=list)
    _seen: set[str] = field(default_factory=set)

    def note(self, msg: str) -> None:
        if msg not in self._seen:
            self._seen.add(msg)
            self.notes.append(msg)

    # -- targets -----------------------------------------------------------
    @staticmethod
    def _percent_flagged(step: dict, target_key: str) -> bool:
        """True if Garmin marked the power values as % of FTP, not watts."""
        if "percent" in target_key or "ftp" in target_key:
            return True
        for k, v in step.items():
            if "unit" in k.lower() and re.search(r"percent|ftp", json.dumps(v), re.I):
                return True
        return False

    def power(self, step: dict, target_key: str) -> str:
        v1, v2 = step.get("targetValueOne"), step.get("targetValueTwo")
        lo, hi = sorted(float(v) for v in (v1 if v1 is not None else v2,
                                           v2 if v2 is not None else v1))
        if self._percent_flagged(step, target_key):
            if hi <= 3:  # stored as a fraction (0.88) rather than 88
                lo, hi = lo * 100, hi * 100
            self.note("Garmin stored power as % of FTP; kept as percentages.")
            return _range(round(lo), round(hi), "%")
        if self.ftp:
            self.note(f"Power converted from watts at FTP {self.ftp:g} W.")
            return _range(round(lo / self.ftp * 100), round(hi / self.ftp * 100), "%")
        self.note("Power left in watts (no --ftp given), so it won't scale with FTP.")
        return _range(round(lo), round(hi), "w")

    def target(self, step: dict) -> str:
        tkey = _key(step.get("targetType"), "workoutTargetTypeKey")
        zone = step.get("zoneNumber")
        has_values = step.get("targetValueOne") is not None or step.get("targetValueTwo") is not None
        if tkey.startswith("power"):
            if has_values:
                return self.power(step, tkey)
            if zone:
                self.note("Uses Garmin power zones (Z#); check they match your app's zones.")
                return f"Z{zone}"
        elif tkey.startswith("heart.rate"):
            self.note("Has a heart-rate target; the app will need HR mode for it.")
            if zone:
                return f"Z{zone} HR"
            if has_values:
                lo = round(step.get("targetValueOne") or step.get("targetValueTwo"))
                hi = round(step.get("targetValueTwo") or step.get("targetValueOne"))
                return f"{_range(lo, hi, 'bpm')} HR"
        elif tkey == "cadence":
            return "freeride " + self.cadence(step.get("targetValueOne"), step.get("targetValueTwo"))
        elif tkey and tkey != "no.target":
            self.note(f"Unsupported target type '{tkey}' written as freeride.")
        self.note("Steps with no power target are written as 'freeride'.")
        return "freeride"

    @staticmethod
    def cadence(v1: Any, v2: Any) -> str:
        lo = round(float(v1 if v1 is not None else v2))
        hi = round(float(v2 if v2 is not None else v1))
        return _range(min(lo, hi), max(lo, hi), "rpm")

    # -- steps -------------------------------------------------------------
    def duration(self, step: dict) -> tuple[str, float]:
        cond = _key(step.get("endCondition"), "conditionTypeKey")
        val = step.get("endConditionValue")
        if cond == "time" and val:
            return fmt_duration(val), float(val)
        if cond == "lap.button":
            self.note("Some steps end on the lap button; written as 'lap' (ride until you skip).")
            return "lap", 0.0
        if cond == "distance" and val:
            self.note("Some steps are distance-based; trainer distance depends on speed, so check them.")
            return f"{float(val) / 1000:.2f}km", 0.0
        self.note(f"Unknown step length '{cond or 'none'}' written as 'lap'.")
        return "lap", 0.0

    def step_lines(self, step: dict) -> tuple[list[str], float]:
        dur, secs = self.duration(step)
        parts = [dur, self.target(step)]
        if _key(step.get("secondaryTargetType"), "workoutTargetTypeKey") == "cadence":
            parts.append(self.cadence(step.get("secondaryTargetValueOne"),
                                      step.get("secondaryTargetValueTwo")))
        lines: list[str] = []
        cue = " ".join(str(step.get("description") or "").split())
        if cue and re.search(r"[\d%]", cue):
            lines.append(f"# cue: {cue}")  # digits would confuse the step parser
            cue = ""
        lines.append("- " + " ".join(([cue] if cue else []) + parts))
        return lines, secs

    def repeat_body(self, group: dict) -> tuple[list[str], float]:
        lines: list[str] = []
        secs = 0.0
        for st in _ordered(group.get("workoutSteps")):
            if _is_repeat(st):
                n = int(st.get("numberOfIterations") or 1)
                self.note("Nested repeats were expanded, since the shorthand has one repeat level.")
                inner, inner_secs = self.repeat_body(st)
                lines += inner * n
                secs += inner_secs * n
            else:
                more, s = self.step_lines(st)
                lines += more
                secs += s
        return lines, secs

    # -- whole workout -----------------------------------------------------
    def workout(self, wk: dict, scheduled: str = "") -> str:
        blocks: list[tuple[str, list[str]]] = []
        total = 0.0
        for seg in sorted(wk.get("workoutSegments") or [], key=lambda s: s.get("segmentOrder") or 0):
            for st in _ordered(seg.get("workoutSteps")):
                if _is_repeat(st):
                    n = int(st.get("numberOfIterations") or 1)
                    body, secs = self.repeat_body(st)
                    blocks.append((f"Main Set {n}x", body))
                    total += secs * n
                    if st.get("skipLastRestStep"):
                        self.note("Garmin skips the last recovery of the final repeat; the shorthand keeps it.")
                    continue
                header = HEADERS.get(_key(st.get("stepType"), "stepTypeKey"), "Main Set")
                more, secs = self.step_lines(st)
                total += secs
                if blocks and blocks[-1][0] == header:
                    blocks[-1][1].extend(more)
                else:
                    blocks.append((header, more))

        est = wk.get("estimatedDurationInSecs")
        if est and total and abs(total - est) / est > 0.05:
            self.note(f"Converted length {fmt_duration(total)} differs from Garmin's "
                      f"estimate {fmt_duration(est)}; compare with FasCat.")

        head = [f"# {wk.get('workoutName') or 'Garmin workout'}"]
        src = "From Garmin Connect" + (f", scheduled {scheduled}" if scheduled else "")
        sport = _key(wk.get("sportType"), "sportTypeKey")
        head.append(f"# {src}. Sport: {sport or 'unknown'}. Length: {fmt_duration(total) if total else 'open-ended'}.")
        desc = " ".join(str(wk.get("description") or "").split())
        if desc:
            head.append(f"# Description: {desc}")
        if self.notes:
            head.append("# Check before riding:")
            head += [f"#   - {n}" for n in self.notes]
        body = ["\n".join([hdr] + lines) for hdr, lines in blocks]
        return "\n".join(head) + "\n\n" + "\n\n".join(body) + "\n"


def convert(wk: dict, ftp: float | None, scheduled: str = "") -> tuple[str, list[str]]:
    conv = Converter(ftp)
    text = conv.workout(wk, scheduled)
    return text, conv.notes


# ---------------------------------------------------------------------------
# Garmin Connect access
# ---------------------------------------------------------------------------

def connect(tokens_dir: Path):
    try:
        from garminconnect import Garmin
    except ImportError:
        sys.exit("garminconnect isn't installed. Run:  pip install -U garminconnect")
    if (tokens_dir / "garmin_tokens.json").exists():
        try:
            g = Garmin()
            g.login(str(tokens_dir))
            return g
        except Exception as e:  # stale or revoked tokens
            print(f"Saved Garmin login didn't work ({type(e).__name__}); signing in again.")
    email = input("Garmin email: ").strip()
    password = getpass("Garmin password (not saved): ")
    g = Garmin(email, password, prompt_mfa=lambda: input("Garmin MFA code: ").strip())
    g.login(str(tokens_dir))
    return g


def schedule_items(resp: Any) -> list[dict]:
    """Pull the list of scheduled entries out of Garmin's schedule response."""
    if isinstance(resp, dict):
        lists = [v for v in resp.values() if isinstance(v, list)]
        resp = lists[0] if lists else []
    return [x for x in resp if isinstance(x, dict)] if isinstance(resp, list) else []


def item_fields(it: dict) -> tuple[Any, str, str, dict | None]:
    w = it.get("workout") if isinstance(it.get("workout"), dict) else {}
    wid = it.get("workoutId") or w.get("workoutId")
    when = str(it.get("date") or it.get("scheduledDate") or it.get("calendarDate")
               or it.get("workoutScheduleDate") or "")[:10]
    name = it.get("workoutName") or it.get("title") or w.get("workoutName") or ""
    embedded = w if w.get("workoutSegments") else (it if it.get("workoutSegments") else None)
    return wid, when, name, embedded


def safe_name(text: str) -> str:
    cleaned = re.sub(r"[^\w .-]+", " ", text, flags=re.UNICODE)
    return re.sub(r"\s+", " ", cleaned).strip()[:80] or "workout"


def is_cycling(wk: dict) -> bool:
    sport = _key(wk.get("sportType"), "sportTypeKey").lower()
    return "cycl" in sport or "bik" in sport


def save(out: Path, base: str, wk: dict, text: str) -> None:
    (out / "raw").mkdir(parents=True, exist_ok=True)
    (out / "raw" / f"{base}.json").write_text(json.dumps(wk, indent=2), encoding="utf-8")
    (out / f"{base}.txt").write_text(text, encoding="utf-8")


def pull(args: argparse.Namespace) -> None:
    out = Path(args.out).expanduser()
    start = date.fromisoformat(args.start) if args.start else date.today()
    end = start + timedelta(days=args.days - 1)
    g = connect(Path(args.tokens).expanduser())

    if not hasattr(g, "get_scheduled_workouts_by_period"):
        sys.exit("Your garminconnect is too old. Run:  pip install -U garminconnect")
    resp = g.get_scheduled_workouts_by_period(start.isoformat(), end.isoformat())
    (out / "raw").mkdir(parents=True, exist_ok=True)
    sched_file = out / "raw" / f"_schedule_{start}_{end}.json"
    sched_file.write_text(json.dumps(resp, indent=2), encoding="utf-8")

    items = schedule_items(resp)
    print(f"Garmin calendar {start} to {end}: {len(items)} scheduled item(s).")
    if not items:
        print(f"Nothing found. If you expected workouts, the raw response is in {sched_file}.")
        return

    saved = 0
    for it in items:
        wid, when, name, wk = item_fields(it)
        if wk is None and wid:
            time.sleep(1)  # be gentle with Garmin's servers
            wk = g.get_workout_by_id(wid)
        if not wk:
            print(f"  skipped an entry with no workout data ({name or 'unnamed'}); see {sched_file}")
            continue
        if not args.all_sports and not is_cycling(wk):
            print(f"  skipped {when} {name or wk.get('workoutName')} (not cycling)")
            continue
        name = wk.get("workoutName") or name or f"workout {wid}"
        text, notes = convert(wk, args.ftp, when)
        base = safe_name(f"{when} {name}")
        save(out, base, wk, text)
        saved += 1
        flag = f"  ({len(notes)} thing(s) to check)" if notes else ""
        print(f"  saved {base}.txt{flag}")
    print(f"Done: {saved} workout(s) in {out}")


def from_json(args: argparse.Namespace) -> None:
    out = Path(args.out).expanduser()
    for f in args.from_json:
        path = Path(f).expanduser()
        wk = json.loads(path.read_text(encoding="utf-8"))
        if not wk.get("workoutSegments"):
            print(f"{path}: not a Garmin workout (no workoutSegments); skipped.")
            continue
        when = path.stem[:10] if re.match(r"\d{4}-\d\d-\d\d", path.stem) else ""
        text, _ = convert(wk, args.ftp, when)
        out.mkdir(parents=True, exist_ok=True)
        (out / f"{safe_name(path.stem)}.txt").write_text(text, encoding="utf-8")
        print(text)


def main() -> None:
    p = argparse.ArgumentParser(description="Pull scheduled Garmin Connect workouts as shorthand text.")
    p.add_argument("--ftp", type=float, help="FTP in watts (use the FTP FasCat uses)")
    p.add_argument("--days", type=int, default=7, help="how many days ahead to pull (default 7)")
    p.add_argument("--start", help="first date, YYYY-MM-DD (default today)")
    p.add_argument("--out", default="garmin_workouts", help="output folder (default ./garmin_workouts)")
    p.add_argument("--tokens", default="~/.garminconnect", help="where login tokens are kept")
    p.add_argument("--all-sports", action="store_true", help="also convert non-cycling workouts")
    p.add_argument("--from-json", nargs="+", metavar="FILE", help="convert saved Garmin JSON offline")
    args = p.parse_args()
    if args.days < 1:
        p.error("--days must be at least 1")
    from_json(args) if args.from_json else pull(args)


if __name__ == "__main__":
    main()
