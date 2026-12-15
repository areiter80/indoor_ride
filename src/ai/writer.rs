//! The AI builder: a plain-English request, or pasted workout text, becomes workout
//! shorthand. The answer is checked with the builder's own reader; if it doesn't read,
//! Claude gets one try to fix it. The result goes into the builder's editor, where it's
//! previewed and saved like typed text: nothing here writes a file.

use serde_json::{json, Value};

use super::api::{assistant_turn, user_turn, AiError, Effort, Request};
use super::client::Claude;
use crate::metrics::workout_stats::ZoneBounds;
use crate::workouts::draft::analyse;
use crate::workouts::limits::StepLimits;

/// Room for thinking and the answer.
const MAX_TOKENS: u32 = 16_000;
/// Workout names are file names: kept short.
const LONGEST_NAME: usize = 60;

/// What the rider asked for.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkoutAsk {
    /// The request, or pasted workout text.
    pub request: String,
    /// The workout in the editor, to change: its name and text. None if the editor is
    /// empty.
    pub current: Option<(String, String)>,
    pub limits: StepLimits,
    pub zones: ZoneBounds,
}

/// Claude's workout.
#[derive(Debug, Clone, PartialEq)]
pub struct WrittenWorkout {
    pub name: String,
    pub shorthand: String,
    /// Claude's assumptions, if it made any.
    pub note: String,
    /// What's still wrong with it after Claude's one try to fix it; the builder shows it
    /// on its line.
    pub problem: Option<String>,
}

/// Ask Claude for a workout.
pub async fn write_workout(claude: &Claude, ask: &WorkoutAsk) -> Result<WrittenWorkout, AiError> {
    let mut request = Request {
        max_tokens: MAX_TOKENS,
        system: system_prompt(ask.limits),
        messages: vec![user_turn(&first_turn(ask))],
        effort: Effort::Medium,
        schema: Some(schema()),
    };
    let reply = claude.send(&request).await?;
    let mut workout = read_answer(&reply.text)?;
    let Some(problem) = problem_with(&workout, ask) else {
        return Ok(workout);
    };

    // One try to fix it. Claude's turn goes back unchanged, thinking blocks included.
    tracing::info!("Claude's workout doesn't read ({problem}); asking for a fix");
    request.messages.push(assistant_turn(&reply.content));
    request.messages.push(user_turn(&format!(
        "The app can't use that workout: {problem}. Send the whole workout again with that \
         fixed, in the same JSON form."
    )));
    let reply = claude.send(&request).await?;
    workout = read_answer(&reply.text)?;
    workout.problem = problem_with(&workout, ask);
    Ok(workout)
}

/// What's wrong with the workout, read as the builder would read it.
fn problem_with(workout: &WrittenWorkout, ask: &WorkoutAsk) -> Option<String> {
    let analysis = analyse(&workout.shorthand, &workout.name, ask.limits, &ask.zones);
    analysis.workout.err().map(|problem| problem.to_string())
}

/// The answer's JSON.
fn read_answer(text: &str) -> Result<WrittenWorkout, AiError> {
    let answer: Value = serde_json::from_str(text)
        .map_err(|e| AiError::Unreadable(format!("it isn't the JSON asked for ({e})")))?;
    let field = |key: &str| {
        answer[key]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| AiError::Unreadable(format!("it has no \"{key}\"")))
    };
    let shorthand = field("shorthand")?.replace("\r\n", "\n").trim().to_string();
    if shorthand.is_empty() {
        return Err(AiError::Unreadable("the workout is empty".to_string()));
    }
    let name: String = field("name")?
        .chars()
        .filter(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .filter(|c| !c.is_control())
        .take(LONGEST_NAME)
        .collect();
    Ok(WrittenWorkout {
        name: name.trim().to_string(),
        shorthand,
        note: field("note")?.trim().to_string(),
        problem: None,
    })
}

/// The shape of the answer.
fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string" },
            "shorthand": { "type": "string" },
            "note": { "type": "string" }
        },
        "required": ["name", "shorthand", "note"],
        "additionalProperties": false
    })
}

/// The instructions: the shorthand and the rider's limits. The same for every request.
fn system_prompt(limits: StepLimits) -> String {
    let ftp = f64::from(limits.ftp_watts.max(1));
    let percent = |watts: u16| (f64::from(watts) * 100.0 / ftp).round();
    format!(
        r##"You write indoor cycling workouts for one rider's trainer app. The app rides them in ERG mode on a smart trainer, reading its own workout shorthand:

- A line starting "# " is a comment. Comments at the top are the workout's description: one or two lines on what the workout is for.
- "# cue: text" on its own line shows the text at the start of the next step. Cue text never goes on a step line.
- A block starts with a header line, like "Warmup", "Main Set" or "Cooldown". A blank line ends a block. Every block has at least one step.
- "Main Set 3x" (or "3x" alone as the header) rides the block 3 times. Repeats don't nest: write nested repeats out as separate blocks.
- A step is "- <length> <target>", with an optional cadence after the target.
- Lengths: "1h5m", "12m", "1m30" (1 minute 30 seconds), "30s". "lap" lasts until the rider skips the step; use it only when asked for an open-ended step.
- Targets in % of FTP, decimals allowed: "92%" steady; "88-93%" a band (ERG holds its middle); "ramp 50-75%" a steady change across the step. Absolute watts, "250w" or "240-260w", only when the request gives watts. "freeride" means no ERG target.
- Cadence, shown to the rider but not enforced: "90rpm" or "85-95rpm".
- The app can't read zone names (Z2, SST), heart-rate targets, distances or perceived effort as targets. Turn them into % of FTP with the rider's zones, and say so in the note.

Example:
# Sweet spot 3x15 for muscular endurance.
Warmup
- 10m ramp 50-75%

Main Set 3x
# cue: Stay seated, smooth pedaling
- 15m 88-93% 90rpm
- 5m 55%

Cooldown
- 8m ramp 65-45%

Limits: a step above {steady:.0}% of FTP may last at most {long} seconds, and no target may go above {ceiling:.0}% of FTP. A longer or higher step can't be ridden.

When the request is pasted workout text from a coach or another app, keep its structure, lengths and intensities. When there's a current workout and the request asks for a change, change only what's asked. Unless the request says otherwise, start with a warmup and end with a cooldown.

Answer with JSON: "name" is a short workout name (it becomes the file name: letters, digits, spaces and hyphens), "shorthand" is the whole workout, and "note" is one or two plain sentences on any assumption you made, such as how zones or efforts were read or what was left out, or "" if there were none."##,
        steady = percent(limits.steady_max_watts),
        long = limits.long_step_seconds,
        ceiling = percent(limits.ceiling_watts),
    )
}

/// The rider's numbers, the current workout and the request.
fn first_turn(ask: &WorkoutAsk) -> String {
    let tops = ask.zones.tops;
    let mut text = format!(
        "The rider's FTP is {} W. The top of each power zone in % of FTP: Z1 {}, Z2 {}, Z3 {}, \
         Z4 {}, Z5 {}, Z6 {}; Z7 is above that. Sweet spot is {}-{}%.\n\n",
        ask.limits.ftp_watts,
        tops[0],
        tops[1],
        tops[2],
        tops[3],
        tops[4],
        tops[5],
        ask.zones.sweet_spot.0,
        ask.zones.sweet_spot.1,
    );
    if let Some((name, current)) = &ask.current {
        text.push_str(&format!(
            "The current workout, named \"{name}\":\n<workout>\n{}\n</workout>\n\n",
            current.trim()
        ));
    }
    text.push_str(&format!(
        "The request:\n<request>\n{}\n</request>",
        ask.request.trim()
    ));
    text
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::ai::client::fake::*;
    use crate::secrets::{MemorySecrets, SecretName};

    fn ask(request: &str, current: Option<(&str, &str)>) -> WorkoutAsk {
        WorkoutAsk {
            request: request.to_string(),
            current: current.map(|(n, t)| (n.to_string(), t.to_string())),
            limits: StepLimits {
                ftp_watts: 250,
                steady_max_watts: 375,
                ceiling_watts: 800,
                long_step_seconds: 60,
            },
            zones: ZoneBounds {
                tops: [55.0, 75.0, 90.0, 105.0, 120.0, 150.0],
                sweet_spot: (88.0, 94.0),
            },
        }
    }

    fn claude(transport: &Arc<FakeTransport>) -> Claude {
        Claude::new(
            transport.clone(),
            Arc::new(MemorySecrets::with(SecretName::ClaudeApiKey, "sk-ant-k")),
            "claude-haiku-5-5",
        )
    }

    fn answer(name: &str, shorthand: &str, note: &str) -> String {
        json!({ "name": name, "shorthand": shorthand, "note": note }).to_string()
    }

    const GOOD: &str = "# Threshold\nWarmup\n- 10m ramp 50-75%\n\nMain Set 2x\n- 10m 95-100%\n- 5m 55%\n\nCooldown\n- 5m 50%";

    #[tokio::test]
    async fn a_good_answer_is_used_as_it_is() {
        let transport = FakeTransport::answering(vec![text(&answer(
            "Threshold 2x10",
            GOOD,
            "Z4 read as 95-100%.",
        ))]);
        let ask = ask("2x10 at threshold", None);
        let written = write_workout(&claude(&transport), &ask).await.unwrap();
        assert_eq!(
            written,
            WrittenWorkout {
                name: "Threshold 2x10".to_string(),
                shorthand: GOOD.to_string(),
                note: "Z4 read as 95-100%.".to_string(),
                problem: None,
            }
        );

        let bodies = transport.bodies();
        assert_eq!(bodies.len(), 1);
        let body = &bodies[0];
        assert_eq!(body["output_config"]["effort"], "medium");
        assert_eq!(body["output_config"]["format"]["type"], "json_schema");
        assert_eq!(
            body["output_config"]["format"]["schema"]["required"],
            json!(["name", "shorthand", "note"])
        );
        let system = body["system"].as_str().unwrap();
        assert!(
            system.contains("above 150% of FTP may last at most 60 seconds"),
            "{system}"
        );
        assert!(system.contains("above 320% of FTP"), "{system}");
        let user = body["messages"][0]["content"][0]["text"].as_str().unwrap();
        assert!(user.contains("FTP is 250 W"), "{user}");
        assert!(user.contains("Z2 75"), "{user}");
        assert!(
            user.contains("<request>\n2x10 at threshold\n</request>"),
            "{user}"
        );
        assert!(!user.contains("<workout>"), "{user}");
    }

    #[tokio::test]
    async fn the_current_workout_goes_with_the_request() {
        let transport = FakeTransport::answering(vec![text(&answer("Easier", GOOD, ""))]);
        let ask = ask("make it easier", Some(("Old one", "Main\n- 10m 90%")));
        write_workout(&claude(&transport), &ask).await.unwrap();
        let user = transport.bodies()[0]["messages"][0]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(
            user.contains("named \"Old one\":\n<workout>\nMain\n- 10m 90%\n</workout>"),
            "{user}"
        );
    }

    #[tokio::test]
    async fn a_workout_that_doesnt_read_gets_one_fix() {
        let bad = "Main Set\n- 10m Z3";
        let transport = FakeTransport::answering(vec![
            text(&answer("Tempo", bad, "")),
            text(&answer("Tempo", GOOD, "")),
        ]);
        let written = write_workout(&claude(&transport), &ask("tempo", None))
            .await
            .unwrap();
        assert_eq!(written.shorthand, GOOD);
        assert_eq!(written.problem, None);

        let bodies = transport.bodies();
        assert_eq!(bodies.len(), 2);
        let messages = bodies[1]["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[0], bodies[0]["messages"][0], "append-only");
        // Claude's turn passed back whole, thinking block and signature included.
        assert_eq!(messages[1]["role"], "assistant");
        assert_eq!(messages[1]["content"][0]["type"], "thinking");
        assert_eq!(messages[1]["content"][0]["signature"], "sig");
        let fix = messages[2]["content"][0]["text"].as_str().unwrap();
        assert!(
            fix.starts_with("The app can't use that workout: Line 2:"),
            "{fix}"
        );
    }

    #[tokio::test]
    async fn a_workout_still_wrong_after_the_fix_comes_back_with_its_problem() {
        let too_hard = "Main Set\n- 5m 200%";
        let transport = FakeTransport::answering(vec![
            text(&answer("Hard", too_hard, "")),
            text(&answer("Hard", too_hard, "")),
        ]);
        let written = write_workout(&claude(&transport), &ask("very hard", None))
            .await
            .unwrap();
        assert_eq!(written.shorthand, too_hard);
        assert!(written.problem.is_some());
        assert_eq!(transport.bodies().len(), 2, "only one fix");
    }

    #[tokio::test]
    async fn an_answer_that_isnt_the_json_is_an_error() {
        for reply in [
            "Here is your workout: ...".to_string(),
            json!({ "name": "x", "note": "" }).to_string(),
            answer("x", "  ", ""),
        ] {
            let transport = FakeTransport::answering(vec![text(&reply)]);
            let result = write_workout(&claude(&transport), &ask("x", None)).await;
            assert!(
                matches!(result, Err(AiError::Unreadable(_))),
                "{reply}: {result:?}"
            );
        }
    }

    #[test]
    fn names_lose_what_a_file_name_cant_have() {
        let read = read_answer(&answer(
            "  Over/Under: 3x9 \"hard\"  ",
            "Main\n- 1m 50%",
            " ",
        ))
        .unwrap();
        assert_eq!(read.name, "OverUnder 3x9 hard");
        assert_eq!(read.note, "");
        let long = read_answer(&answer(&"x".repeat(200), "Main\n- 1m 50%", "")).unwrap();
        assert_eq!(long.name.len(), LONGEST_NAME);
    }
}
