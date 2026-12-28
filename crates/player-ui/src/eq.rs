//! Ekolayzır sabitleri ve kazanç sınırlaması. Presetler ve `af` filtre dizesi
//! `player_core::eq` içindedir; bu modül yalnızca UI tarafının kullandığı yardımcıları sunar.

pub use player_core::eq::{EQ_FREQUENCIES_HZ as BAND_FREQUENCIES_HZ, EQ_GAIN_MAX_DB as GAIN_MAX_DB, EQ_GAIN_MIN_DB as GAIN_MIN_DB};

/// Kazancı `[-12, +12]` dB aralığına sıkıştırır; NaN 0 olur.
pub fn clamp_gain(db: f32) -> f32 {
    if db.is_nan() {
        0.0
    } else {
        db.clamp(GAIN_MIN_DB, GAIN_MAX_DB)
    }
}

/// Bantlar elle değiştirildiğinde yapılandırmaya yazılan ad (dilden bağımsız sabit).
pub const CUSTOM_PRESET: &str = "Özel";

/// Presetin arayüzde gösterilecek adı.
pub fn preset_label(name: &str) -> &str {
    if name == CUSTOM_PRESET {
        i18n::tr(CUSTOM_PRESET, "Custom")
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_limits() {
        assert_eq!(clamp_gain(20.0), GAIN_MAX_DB);
        assert_eq!(clamp_gain(-99.0), GAIN_MIN_DB);
        assert_eq!(clamp_gain(f32::NAN), 0.0);
        assert_eq!(BAND_FREQUENCIES_HZ.len(), 10);
    }
}
