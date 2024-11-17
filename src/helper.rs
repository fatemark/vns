use ggez::graphics;


trait IsEmoji {
    fn is_emoji(&self) -> bool;
}

impl IsEmoji for char {
    fn is_emoji(&self) -> bool {
        matches!(self,
            '\u{1F300}'..='\u{1F9FF}' |  // Miscellaneous Symbols and Pictographs
            '\u{1F600}'..='\u{1F64F}' |  // Emoticons
            '\u{1F680}'..='\u{1F6FF}' |  // Transport and Map Symbols
            '\u{2600}'..='\u{26FF}' |    // Miscellaneous Symbols
            '\u{2700}'..='\u{27BF}' |    // Dingbats
            '\u{1F900}'..='\u{1F9FF}' |  // Supplemental Symbols and Pictographs
            '\u{1FA70}'..='\u{1FAFF}' |  // Symbols and Pictographs Extended-A
            '\u{FE00}'..='\u{FE0F}' |    // Variation Selectors
            '\u{1F1E6}'..='\u{1F1FF}' |  // Regional Indicator Symbols
            '\u{1F000}'..='\u{1F0FF}' |  // Mahjong Tiles
            '\u{1F100}'..='\u{1F1FF}' |  // Enclosed Alphanumeric Supplement
            '\u{1F200}'..='\u{1F2FF}' |  // Enclosed Ideographic Supplement
            '\u{2000}'..='\u{206F}' |    // General Punctuation (includes some emoji-related chars)
            '\u{20D0}'..='\u{20FF}' |    // Combining Diacritical Marks for Symbols
            '\u{2100}'..='\u{214F}' |    // Letterlike Symbols
            '\u{2300}'..='\u{23FF}' |    // Miscellaneous Technical
            '\u{2B00}'..='\u{2BFF}'      // Miscellaneous Symbols and Arrows
        )
    }
}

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

pub fn create_mixed_text(text: &str, scale: f32) -> (graphics::Text, Vec<(String, usize)>) {
    let mut text_builder = graphics::Text::new("");
    let mut current_text = String::new();
    let mut emojis = Vec::new();
    let mut char_index = 0;
    
    for c in text.chars() {
        if c.is_emoji() {
            // Store emoji and its position
            emojis.push((c.to_string(), char_index));
            
            // If we have accumulated regular text, add it first
            if !current_text.is_empty() {
                text_builder.add(graphics::TextFragment::new(&current_text)
                    .scale(scale)
                    .font("HostGroteskBoldRegular"));
                current_text.clear();
            }
            
            // Add a space instead of the emoji
            text_builder.add(graphics::TextFragment::new(" ")
                .scale(scale)
                .font("HostGroteskBoldRegular"));
        } else {
            current_text.push(c);
        }
        char_index += 1;
    }
    
    // Add any remaining regular text
    if !current_text.is_empty() {
        text_builder.add(graphics::TextFragment::new(&current_text)
            .scale(scale)
            .font("HostGroteskBoldRegular"));
    }
    
    (text_builder, emojis)
}