mod material;
pub(crate) use material::{Material, vertical};

use gpui::{TitlebarOptions, point, px};

pub(crate) const HEIGHT: f32 = 48.;
const TRAFFIC_LIGHT_TOP: f32 = 17.;
const TRAFFIC_LIGHT_LEFT: f32 = 12.;

pub(crate) fn options() -> TitlebarOptions {
    TitlebarOptions {
        title: Some("Roder Flash".into()),
        appears_transparent: cfg!(target_os = "macos"),
        traffic_light_position: cfg!(target_os = "macos")
            .then(|| point(px(TRAFFIC_LIGHT_LEFT), px(TRAFFIC_LIGHT_TOP))),
    }
}

pub(crate) fn leading_inset(fullscreen: bool) -> f32 {
    if cfg!(target_os = "macos") && !fullscreen {
        84.
    } else {
        8.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_controls_share_the_tab_row_on_macos() {
        let options = options();
        assert_eq!(options.appears_transparent, cfg!(target_os = "macos"));
        if cfg!(target_os = "macos") {
            let position = options.traffic_light_position.unwrap();
            assert_eq!(position.y, px((HEIGHT - 14.) / 2.));
            assert!(leading_inset(false) > TRAFFIC_LIGHT_LEFT + 3. * 20.);
        } else {
            assert!(options.traffic_light_position.is_none());
        }
    }

    #[test]
    fn fullscreen_does_not_reserve_space_for_hidden_controls() {
        assert_eq!(leading_inset(true), 8.);
    }
}
