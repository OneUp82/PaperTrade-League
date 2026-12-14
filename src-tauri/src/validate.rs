//! Checks for every value that comes from the window before it is used.

use jiff::civil::Date;

pub fn symbol(s: &str) -> Result<String, String> {
    let s = s.trim();
    let ok = (1..=24).contains(&s.len())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '^' | '=' | '-' | '_'));
    if ok {
        Ok(s.to_ascii_uppercase())
    } else {
        Err("Invalid ticker".into())
    }
}

pub fn symbols(list: &[String]) -> Result<Vec<String>, String> {
    if list.len() > 200 {
        return Err("Too many tickers at once".into());
    }
    list.iter().map(|s| symbol(s)).collect()
}

pub fn date(s: &str) -> Result<Date, String> {
    crate::time::parse_date(s).ok_or_else(|| "Invalid date".to_string())
}

pub fn currency(s: &str) -> Result<String, String> {
    let s = s.trim();
    if s.len() == 3 && s.chars().all(|c| c.is_ascii_alphabetic()) {
        Ok(s.to_string())
    } else {
        Err("Invalid currency".into())
    }
}

fn clean_text(s: &str, max: usize, what: &str) -> Result<String, String> {
    let s: String = s.chars().filter(|c| !c.is_control()).collect();
    let s = s.trim().to_string();
    if s.is_empty() || s.chars().count() > max {
        return Err(format!("{what} must be between 1 and {max} characters"));
    }
    Ok(s)
}

pub fn list_name(s: &str) -> Result<String, String> {
    clean_text(s, 40, "The name")
}

/// Player nickname: letters, digits, spaces and a few signs.
pub fn nickname(s: &str) -> Result<String, String> {
    let s = clean_text(s, 24, "The nickname")?;
    if s.chars().count() < 2 || !s.chars().all(|c| c.is_alphanumeric() || " -_.".contains(c)) {
        return Err("The nickname can only have letters, digits, spaces and - _ .".into());
    }
    Ok(s)
}

pub fn search_query(s: &str) -> Result<String, String> {
    clean_text(s, 60, "The search")
}

/// Company name used in news searches. Quotes are removed so they cannot change the query.
pub fn company_name(s: &str) -> Result<String, String> {
    let s: String = s.chars().filter(|c| *c != '"').collect();
    clean_text(&s, 80, "Selskapsnavnet")
}

pub fn setting_key(s: &str) -> Result<String, String> {
    let ok = (1..=40).contains(&s.len())
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_'));
    if ok {
        Ok(s.to_string())
    } else {
        Err("Ugyldig innstilling".into())
    }
}

pub fn setting_value(s: &str) -> Result<(), String> {
    if s.len() > 64 * 1024 {
        Err("Innstillingen er for stor".into())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_are_checked() {
        assert_eq!(symbol(" eqnr.ol ").unwrap(), "EQNR.OL");
        assert_eq!(symbol("^GSPC").unwrap(), "^GSPC");
        assert_eq!(symbol("USDNOK=X").unwrap(), "USDNOK=X");
        assert_eq!(symbol("005930.KS").unwrap(), "005930.KS");
        assert!(symbol("").is_err());
        assert!(symbol("AAPL/../x").is_err());
        assert!(symbol("A B").is_err());
        assert!(symbol(&"A".repeat(30)).is_err());
    }

    #[test]
    fn text_is_cleaned() {
        assert_eq!(list_name("  Tech \n").unwrap(), "Tech");
        assert!(list_name("   ").is_err());
        assert_eq!(company_name("NVIDIA\" OR \"x").unwrap(), "NVIDIA OR x");
        assert!(setting_key("chart.style").is_ok());
        assert!(setting_key("Chart Style").is_err());
        assert!(date("2023-05-05").is_ok());
        assert!(date("05.05.2023").is_err());
    }
}
