use super::{MissingSpectra, PhotonOptions};

#[test]
fn default_options_serialize_without_the_p152_keys() {
    let value = serde_json::to_value(PhotonOptions::default()).unwrap();
    let object = value.as_object().unwrap();
    assert!(!object.contains_key("missing_spectra"));
    assert!(!object.contains_key("exclude_xrays"));
    // The round trip is byte-identical.
    let text = serde_json::to_string(&PhotonOptions::default()).unwrap();
    let again: PhotonOptions = serde_json::from_str(&text).unwrap();
    assert_eq!(serde_json::to_string(&again).unwrap(), text);
}

#[test]
fn explicit_report_and_false_serialize_like_the_default() {
    let explicit: PhotonOptions =
        serde_json::from_str(r#"{"missing_spectra": "report", "exclude_xrays": false}"#).unwrap();
    assert_eq!(
        serde_json::to_string(&explicit).unwrap(),
        serde_json::to_string(&PhotonOptions::default()).unwrap()
    );
}

#[test]
fn requested_options_round_trip_and_unknown_values_are_refused() {
    let options: PhotonOptions =
        serde_json::from_str(r#"{"missing_spectra": "estimate", "exclude_xrays": true}"#).unwrap();
    assert_eq!(options.missing_spectra, MissingSpectra::Estimate);
    assert!(options.exclude_xrays);
    let value = serde_json::to_value(&options).unwrap();
    assert_eq!(value["missing_spectra"], "estimate");
    assert_eq!(value["exclude_xrays"], true);
    assert!(serde_json::from_str::<PhotonOptions>(r#"{"missing_spectra": "guess"}"#).is_err());
}
