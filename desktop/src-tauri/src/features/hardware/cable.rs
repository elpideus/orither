//! Virtual sound cables: what a program plays into a cable's one end, others record from the
//! other end. Windows has none of its own, and one takes a driver in the kernel, so the phone's
//! microphone goes through one that the person has installed.

/// The cables people have, by how the names of their two ends start: where Orither plays, and
/// where programs record. The first one found is used.
const CABLES: [(&str, &str); 7] = [
    ("CABLE Input", "CABLE Output"),
    ("CABLE-A Input", "CABLE-A Output"),
    ("CABLE-B Input", "CABLE-B Output"),
    ("CABLE-C Input", "CABLE-C Output"),
    ("CABLE-D Input", "CABLE-D Output"),
    ("Voicemeeter Input", "Voicemeeter Output"),
    ("Voicemeeter Input", "Voicemeeter Out B1"),
];

/// The first cable whose both ends are here: their places among the devices that play and
/// among those that record.
pub fn find(plays: &[String], records: &[String]) -> Option<(usize, usize)> {
    let named = |names: &[String], start: &str| {
        names.iter().position(|name| name.get(..start.len()).is_some_and(|theirs| theirs.eq_ignore_ascii_case(start)))
    };
    CABLES.iter().find_map(|(input, output)| Some((named(plays, input)?, named(records, output)?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(plays: &[&str], records: &[&str]) -> Option<(usize, usize)> {
        let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
        find(&names(plays), &names(records))
    }

    #[test]
    fn finds_both_ends_of_a_cable() {
        let plays = ["Speakers (Realtek(R) Audio)", "CABLE Input (VB-Audio Virtual Cable)"];
        let records = ["CABLE Output (VB-Audio Virtual Cable)", "Microphone (Realtek(R) Audio)"];
        assert_eq!(found(&plays, &records), Some((1, 0)));
        let plays = ["VoiceMeeter Input (VB-Audio VoiceMeeter VAIO)"];
        assert_eq!(found(&plays, &["VoiceMeeter Output (VB-Audio VoiceMeeter VAIO)"]), Some((0, 0)));
        assert_eq!(found(&["Voicemeeter Input (VB-Audio Voicemeeter VAIO)"], &["Voicemeeter Out B1 (VB-Audio Voicemeeter VAIO)"]), Some((0, 0)));
    }

    #[test]
    fn a_cable_with_an_end_turned_off_is_none() {
        assert_eq!(found(&["CABLE Input (VB-Audio Virtual Cable)"], &["Microphone (Realtek(R) Audio)"]), None);
        assert_eq!(found(&["Speakers (Realtek(R) Audio)"], &["CABLE Output (VB-Audio Virtual Cable)"]), None);
        assert_eq!(found(&["Écouteurs"], &["Micro"]), None);
    }

    #[test]
    fn the_plain_cable_goes_before_a_mixer() {
        let plays = ["Voicemeeter Input (VB-Audio)", "CABLE Input (VB-Audio)"];
        let records = ["Voicemeeter Output (VB-Audio)", "CABLE Output (VB-Audio)"];
        assert_eq!(found(&plays, &records), Some((1, 1)));
    }
}
