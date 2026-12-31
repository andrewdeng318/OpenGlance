//! Timed plain text. A colon in speech is not evidence of a speaker name.
use super::{Draft, MAX_TURNS, Turn, draft};

const LIMIT: usize = 7_200_000;

fn elapsed(token: &str) -> Option<usize> {
    let token = if let Some(rest) = token.strip_prefix('[') {
        rest.strip_suffix(']')?
    } else {
        token
    };
    let (clock, fraction) = token.split_once('.').unwrap_or((token, "000"));
    let number = |s: &str| {
        (s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse::<usize>().ok())
            .flatten()
    };
    let mut parts = clock.rsplit(':');
    let seconds = parts.next()?;
    let minutes = parts.next()?;
    let hours = parts.next();
    if parts.next().is_some()
        || seconds.len() != 2
        || number(seconds)? >= 60
        || minutes.len() > 3
        || fraction.len() != 3
        || hours.is_some() && (minutes.len() != 2 || number(minutes)? >= 60)
    {
        return None;
    }
    let hours = hours.unwrap_or("0");
    if hours.len() > 2 {
        return None;
    }
    let ms = ((number(hours)? * 60 + number(minutes)?) * 60 + number(seconds)?) * 1000
        + number(fraction)?;
    (ms < LIMIT).then_some(ms)
}

pub(super) fn parse(raw: &str) -> Option<Draft> {
    let mut lines = raw
        .trim_start_matches('\u{feff}')
        .split(['\r', '\n'])
        .map(str::trim_start)
        .filter(|s| !s.is_empty());
    let mut rows = Vec::new();
    while let Some(line) = lines.next() {
        if rows.len() >= MAX_TURNS {
            return None;
        }
        let (first, rest) = line.split_once(char::is_whitespace)?;
        let (start_ms, name, text) = if let Some(start) = elapsed(first) {
            // A three-column export keeps a literal colon or bracket in the spoken text intact.
            if let Some((label, words)) = line
                .strip_prefix(first)?
                .strip_prefix('\t')
                .and_then(|s| s.split_once('\t'))
            {
                let label = label.trim().trim_end_matches([':', '：']).trim();
                (start, (!label.is_empty()).then_some(label), words)
            } else {
                (start, None, rest)
            }
        } else {
            // A separate heading consists of a speaker followed by the elapsed time.
            let (label, clock) = line.trim_end().rsplit_once(char::is_whitespace)?;
            let start = elapsed(clock)?;
            let text = lines.next()?;
            if elapsed(text.split_whitespace().next()?).is_some() {
                return None;
            }
            (start, Some(label.trim()), text)
        };
        let text = text.trim();
        if text.is_empty()
            || text.len() > 64_000
            || name.is_some_and(|s| {
                s.is_empty() || s.chars().count() > 120 || s.chars().any(char::is_control)
            })
        {
            return None;
        }
        // Only start offsets are archived. The latest estimated end gives the duration.
        rows.push((
            Turn {
                start_ms,
                end_ms: (start_ms + 3000).min(LIMIT),
                text: text.to_owned(),
                cluster: None,
            },
            name.map(str::to_owned),
        ));
    }
    draft(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_is_literal_and_only_explicit_names_form_groups() {
        let result = parse("\u{feff}[0:02] Decision: <draft> &amp; B\r\nSam Lee 0:05\r\nReceived.\r\n00:00:07.050\tSam Lee:\t确认。").unwrap();
        let rows = &result.candidate.turns;
        assert_eq!(rows[0].text, "Decision: <draft> &amp; B");
        assert_eq!(rows[0].cluster, None);
        assert_eq!(result.names[&1], "Sam Lee");
        assert_eq!(rows[1].cluster, rows[2].cluster);
        assert_eq!(rows[2].start_ms, 7050);
        assert_eq!(result.duration(), 10050);
        for suffix in [
            "2:60 bad time",
            "02:00:00 too long",
            "Pat 0:03",
            "00:05\tSam\t",
            "plain notes",
        ] {
            assert!(parse(&format!("[0:01] Good\n{suffix}")).is_none());
        }
    }
}
