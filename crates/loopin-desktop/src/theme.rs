use iced::{color, theme::Palette, Color, Theme};
use loopin_core::model::Theme as Mode;

pub fn create(mode: Mode) -> Theme {
    let palette = match mode {
        Mode::Light => Palette {
            background: color!(0xffffff),
            text: color!(0x37352f),
            primary: color!(0x2383e2),
            success: color!(0x0f7b6c),
            warning: color!(0xcb912f),
            danger: color!(0xeb5757),
        },
        Mode::Dark => Palette {
            background: color!(0x191919),
            text: color!(0xe0e0e0),
            primary: color!(0x529cca),
            success: color!(0x4dab9a),
            warning: color!(0xe3b45d),
            danger: color!(0xff7369),
        },
    };
    Theme::custom("LoopIn".to_owned(), palette)
}

pub fn surface(theme: &Theme) -> Color {
    if theme.palette().background.r < 0.5 {
        color!(0x202020)
    } else {
        color!(0xf7f7f5)
    }
}

pub fn muted(theme: &Theme) -> Color {
    if theme.palette().background.r < 0.5 {
        color!(0xaaaaaa)
    } else {
        color!(0x787774)
    }
}

pub fn line(theme: &Theme) -> Color {
    if theme.palette().background.r < 0.5 {
        color!(0x383838)
    } else {
        color!(0xe8e7e4)
    }
}
