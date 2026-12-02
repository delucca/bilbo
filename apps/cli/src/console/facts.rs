use crate::console::theme::{Style, paint};
use crate::console::view::View;

pub fn lines(view: &View, facts: &[(&str, String)]) -> Vec<String> {
    facts
        .iter()
        .map(|(key, value)| format!("{} {value}", paint(view, Style::Note, &format!("{key}:"))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::lines;
    use crate::console::view::View;

    #[test]
    fn a_fact_is_a_dim_key_and_its_value() {
        let facts = [
            ("kind", "markdown".to_owned()),
            ("records", "1,412".to_owned()),
        ];
        assert_eq!(
            lines(&View::HUMAN, &facts),
            [
                "\x1b[2mkind:\x1b[22m markdown",
                "\x1b[2mrecords:\x1b[22m 1,412"
            ]
        );
        assert_eq!(
            lines(&View::PLAIN, &facts),
            ["kind: markdown", "records: 1,412"]
        );
    }
}
