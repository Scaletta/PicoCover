//! Decides which GameTDB region folders and game codes to try for a cover.

/// GameTDB region folders in the order used when nothing else applies
pub const DEFAULT_REGIONS: [&str; 10] =
    ["EN", "US", "JA", "EU", "FR", "DE", "IT", "ES", "NL", "PT"];

/// A place where a cover may be found
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverCandidate {
    pub region: String,
    pub code: String,
}

/// Region folder that matches the last letter of a game code
fn native_region(code: &str) -> Option<&'static str> {
    Some(match code.chars().last()?.to_ascii_uppercase() {
        'E' => "US",
        'J' => "JA",
        'P' | 'X' | 'Y' | 'U' => "EN",
        'F' => "FR",
        'D' => "DE",
        'I' => "IT",
        'S' => "ES",
        'H' => "NL",
        'K' => "KO",
        _ => return None,
    })
}

/// Last letters of game codes with covers in a region folder.
/// The folders of European languages also hold covers for the common European code (P).
fn code_letters(region: &str) -> &'static str {
    match region {
        "EN" => "PXYU",
        "US" => "E",
        "JA" => "J",
        "FR" => "FP",
        "DE" => "DP",
        "IT" => "IP",
        "ES" => "SP",
        "NL" => "HP",
        "EU" | "PT" => "P",
        "KO" => "K",
        _ => "",
    }
}

/// Region order for a game: the user's choice, then the game's own region, then the rest
pub fn region_order(code: &str, preferred: &[String]) -> Vec<String> {
    let mut order: Vec<String> = Vec::new();
    let preferred = preferred.iter().map(|r| r.trim().to_ascii_uppercase());
    let automatic = native_region(code)
        .into_iter()
        .chain(DEFAULT_REGIONS)
        .map(str::to_string);
    for region in preferred.chain(automatic) {
        if !region.is_empty() && !order.contains(&region) {
            order.push(region);
        }
    }
    order
}

/// Covers of the same game under the code of another region.
/// The first three characters name the game, the fourth its region.
pub fn sibling_candidates(code: &str, regions: &[String]) -> Vec<CoverCandidate> {
    if code.len() != 4 || !code.is_ascii() {
        return Vec::new();
    }
    let game = &code[..3];
    regions
        .iter()
        .flat_map(|region| {
            code_letters(region)
                .chars()
                .map(move |letter| CoverCandidate {
                    region: region.clone(),
                    code: format!("{game}{letter}"),
                })
        })
        .filter(|candidate| candidate.code != code)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| v.to_string()).collect()
    }

    #[test]
    fn game_region_comes_first_by_default() {
        assert_eq!(region_order("IRBE", &[])[..2], ["US", "EN"]);
        assert_eq!(region_order("ABCS", &[])[..2], ["ES", "EN"]);
        assert_eq!(region_order("ABCP", &[]), DEFAULT_REGIONS);
        assert_eq!(region_order("ABC0", &[]), DEFAULT_REGIONS);
    }

    #[test]
    fn preferred_regions_win_and_the_rest_still_follows() {
        let order = region_order("ABCE", &strings(&["fr", " DE", ""]));
        assert_eq!(order[..4], ["FR", "DE", "US", "EN"]);
        assert_eq!(order.len(), DEFAULT_REGIONS.len());
    }

    #[test]
    fn siblings_share_the_game_and_follow_the_region_order() {
        let siblings = sibling_candidates("ABCS", &strings(&["ES", "US", "EN"]));
        let found: Vec<String> = siblings
            .iter()
            .map(|c| format!("{}/{}", c.region, c.code))
            .collect();
        assert_eq!(
            found,
            ["ES/ABCP", "US/ABCE", "EN/ABCP", "EN/ABCX", "EN/ABCY", "EN/ABCU"]
        );
    }

    #[test]
    fn unusual_codes_have_no_siblings() {
        assert!(sibling_candidates("AB", &strings(&["EN"])).is_empty());
    }
}
