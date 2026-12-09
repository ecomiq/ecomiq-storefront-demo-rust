const WHOLE_CURRENCIES: [&str; 10] = [
    "CLP", "COP", "PYG", "JPY", "KRW", "VND", "ISK", "UGX", "XAF", "XOF",
];
const COMMA_DECIMAL_COUNTRIES: [&str; 9] = ["AR", "BO", "BR", "CL", "CO", "EC", "ES", "PY", "UY"];

pub struct Money {
    currency: String,
    country: String,
}

impl Money {
    pub fn new(currency: &str, country: &str) -> Self {
        Self {
            currency: currency.to_uppercase(),
            country: country.to_uppercase(),
        }
    }

    pub fn format(&self, amount: f64) -> String {
        let mut digits = 2;
        if WHOLE_CURRENCIES.contains(&self.currency.as_str()) {
            digits = 0;
        }
        let mut separators = (',', '.');
        if COMMA_DECIMAL_COUNTRIES.contains(&self.country.as_str()) {
            separators = ('.', ',');
        }
        let (group, decimal) = separators;
        let fixed = format!("{:.*}", digits, amount.abs());
        let (whole, fraction) = fixed.split_once('.').unwrap_or((fixed.as_str(), ""));
        let mut grouped = String::new();
        for (index, digit) in whole.chars().enumerate() {
            if index > 0 && (whole.len() - index) % 3 == 0 {
                grouped.push(group);
            }
            grouped.push(digit);
        }
        if !fraction.is_empty() {
            grouped.push(decimal);
            grouped.push_str(fraction);
        }
        let mut sign = "";
        if amount < 0.0
            && fixed
                .chars()
                .any(|digit| digit.is_ascii_digit() && digit != '0')
        {
            sign = "-";
        }
        format!("{sign}{}\u{a0}{grouped}", symbol(&self.currency))
    }
}

fn symbol(currency: &str) -> &str {
    match currency {
        "PEN" => "S/",
        "BRL" => "R$",
        "EUR" => "€",
        "USD" | "COP" | "CLP" | "MXN" | "ARS" | "UYU" => "$",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::Money;

    #[test]
    fn formats_soles_with_cents() {
        assert_eq!(Money::new("PEN", "PE").format(1234.5), "S/\u{a0}1,234.50");
    }

    #[test]
    fn formats_colombian_pesos_without_cents() {
        assert_eq!(Money::new("COP", "CO").format(52940.0), "$\u{a0}52.940");
    }

    #[test]
    fn formats_discounts_as_negative() {
        assert_eq!(Money::new("PEN", "PE").format(-15.8), "-S/\u{a0}15.80");
    }
}
