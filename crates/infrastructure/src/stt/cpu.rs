//! What whisper.cpp needs from the processor. It is built for AVX2, FMA and
//! F16C (see .cargo/config.toml): on a processor without them, the first
//! transcription stops the whole app on an illegal instruction, with no
//! message. Checked before the model is even downloaded.

/// The instructions whisper.cpp is built with, on x86-64.
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
const REQUIRED: [&str; 3] = ["avx2", "fma", "f16c"];

/// The required instructions `has` says are missing, in order.
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
fn missing(has: impl Fn(&str) -> bool) -> Vec<&'static str> {
    REQUIRED.into_iter().filter(|name| !has(name)).collect()
}

/// Why whisper.cpp cannot run on this processor, or `None` if it can.
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
fn refusal(missing: &[&str]) -> Option<String> {
    if missing.is_empty() {
        return None;
    }
    let names = missing
        .iter()
        .map(|name| name.to_uppercase())
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "ce processeur n'a pas les instructions {names} dont la transcription a besoin"
    ))
}

#[cfg(target_arch = "x86_64")]
fn detected(name: &str) -> bool {
    match name {
        "avx" => std::is_x86_feature_detected!("avx"),
        "avx2" => std::is_x86_feature_detected!("avx2"),
        "fma" => std::is_x86_feature_detected!("fma"),
        "f16c" => std::is_x86_feature_detected!("f16c"),
        _ => false,
    }
}

/// Why whisper.cpp cannot run on this computer's processor, if it cannot.
/// Always `None` off x86-64 (Apple Silicon: NEON is always there).
pub fn unsupported() -> Option<String> {
    #[cfg(target_arch = "x86_64")]
    {
        refusal(&missing(detected))
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        None
    }
}

/// One line for the log: the processor's instructions that matter here.
pub fn summary() -> String {
    #[cfg(target_arch = "x86_64")]
    {
        ["avx", "avx2", "fma", "f16c"]
            .into_iter()
            .map(|name| format!("{name}={}", if detected(name) { "oui" } else { "non" }))
            .collect::<Vec<_>>()
            .join(" ")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        std::env::consts::ARCH.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case(&["avx2", "fma", "f16c"], &[])]
    #[case(&["fma", "f16c"], &["avx2"])]
    #[case(&["f16c"], &["avx2", "fma"])]
    #[case(&[], &["avx2", "fma", "f16c"])]
    fn the_missing_instructions_are_named(#[case] present: &[&str], #[case] expected: &[&str]) {
        assert_eq!(missing(|name| present.contains(&name)), expected);
    }

    #[test]
    fn a_complete_processor_is_accepted() {
        assert_eq!(refusal(&[]), None);
    }

    #[test]
    fn a_processor_without_avx2_is_refused_with_the_reason() {
        assert_eq!(
            refusal(&["avx2", "fma"]).as_deref(),
            Some("ce processeur n'a pas les instructions AVX2, FMA dont la transcription a besoin")
        );
    }
}
