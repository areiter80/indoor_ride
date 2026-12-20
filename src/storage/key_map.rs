//! The printable key map: a page listing the ride's keys, to print or keep open while
//! setting up BikeControl. It is written to the data folder as `key-map.html`.

use super::settings::{KeySettings, RideKey};

/// A key's name as a person would say it: `Up` is "Up arrow", `Minus` is "-".
pub fn key_label(name: &str) -> String {
    let label = match name {
        "Up" => "Up arrow",
        "Down" => "Down arrow",
        "Left" => "Left arrow",
        "Right" => "Right arrow",
        "PageUp" => "Page Up",
        "PageDown" => "Page Down",
        "Escape" => "Esc",
        "Minus" => "-",
        "Plus" => "+",
        "Equals" => "=",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        "Backslash" => "\\",
        "Semicolon" => ";",
        "Quote" => "'",
        "OpenBracket" => "[",
        "CloseBracket" => "]",
        other => other,
    };
    label.to_string()
}

/// The key map page.
pub fn key_map_html(keys: &KeySettings) -> String {
    let rows: String = RideKey::ALL
        .iter()
        .map(|action| {
            format!(
                "      <tr><td>{}</td><td><kbd>{}</kbd></td></tr>\n",
                escape(action.label()),
                escape(&key_label(keys.key(*action)))
            )
        })
        .collect();
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Indoor Ride keys</title>
  <style>
    body {{ font: 16px/1.4 -apple-system, "Segoe UI", sans-serif; margin: 2rem; color: #111; background: #fff; }}
    h1 {{ font-size: 1.6rem; margin: 0 0 1rem; }}
    table {{ border-collapse: collapse; min-width: 22rem; }}
    td {{ border-bottom: 1px solid #ccc; padding: 0.5rem 1rem 0.5rem 0; }}
    kbd {{ font: 600 1.1rem ui-monospace, monospace; border: 1px solid #888; border-radius: 4px; padding: 0.1rem 0.5rem; }}
    p {{ max-width: 36rem; }}
  </style>
</head>
<body>
  <h1>Indoor Ride keys</h1>
  <table>
    <tbody>
{rows}    </tbody>
  </table>
  <p>Set BikeControl's buttons to send these keys. Keys only reach Indoor Ride while its
  window is in front, and BikeControl must not connect to the trainer itself.</p>
  <p>To change a key, edit the <code>[keys]</code> section of <code>settings.toml</code> in
  the data folder and restart the app.</p>
</body>
</html>
"#
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::settings::{is_key_name, NAMED_KEYS};

    #[test]
    fn the_page_lists_every_action_with_its_key() {
        let keys = KeySettings {
            end_ride: "Backslash".to_string(),
            ..KeySettings::default()
        };
        let html = key_map_html(&keys);
        assert!(html.contains("<tr><td>Pause / resume</td><td><kbd>Space</kbd></td></tr>"));
        assert!(html.contains(
            "<tr><td>Intensity +5% (heart-rate ride: +5 bpm)</td><td><kbd>Page Up</kbd></td></tr>"
        ));
        assert!(html.contains("<tr><td>End ride (press twice)</td><td><kbd>\\</kbd></td></tr>"));
        assert_eq!(html.matches("<tr>").count(), RideKey::ALL.len());
    }

    #[test]
    fn every_named_key_has_a_label() {
        for name in NAMED_KEYS {
            assert!(is_key_name(name));
            assert!(!key_label(name).is_empty());
        }
        assert_eq!(key_label("S"), "S");
        assert_eq!(key_label("Quote"), "'");
    }

    #[test]
    fn text_is_escaped() {
        assert_eq!(escape(r#"<a & "b">"#), "&lt;a &amp; &quot;b&quot;&gt;");
    }
}
