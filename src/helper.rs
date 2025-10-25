use ggez::graphics::{self, Color, Text, TextFragment};



pub fn format_number(number: i64) -> String {
    if number < 1000 {
        format!("{}", number)
    } else if number < 1_000_000 {  // Thousands
        let whole = number / 1000;
        let decimal = (number % 1000) / 100;
        if whole >= 100 {  // 100k+ should have no decimal
            format!("{}k", whole)
        } else if decimal == 0 {
            format!("{}k", whole)
        } else {
            format!("{}.{}k", whole, decimal)
        }
    } else if number < 1_000_000_000 {  // Millions 
        let whole = number / 1_000_000;
        let decimal = (number % 1_000_000) / 100_000;
        if whole >= 100 {  // 100M+ should have no decimal
            format!("{}M", whole)
        } else {
            format!("{}.{}M", whole, decimal)
        }
    } else if number < 1_000_000_000_000 {  // Billions
        let whole = number / 1_000_000_000;
        let decimal = (number % 1_000_000_000) / 100_000_000;
        if whole >= 100 {  // 100B+ should have no decimal
            format!("{}B", whole)
        } else {
            format!("{}.{}B", whole, decimal)
        }
    } else {  // Trillions
        let whole = number / 1_000_000_000_000;
        let decimal = (number % 1_000_000_000_000) / 100_000_000_000;
        if whole >= 100 {  // 100T+ should have no decimal
            format!("{}T", whole)
        } else {
            format!("{}.{}T", whole, decimal)
        }
    }
}


pub fn format_bank_balance(balance: i64) -> String {
    let mut formatted = balance.to_string();
    let mut result = String::new();
    let len = formatted.len();
    
    for (i, c) in formatted.chars().enumerate() {
        result.push(c);
        if i < len - 1 && (len - i - 1) % 3 == 0 {
            result.push('.');
        }
    }
    
    format!("${}", result)
}


