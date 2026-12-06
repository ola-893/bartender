use fission::op::ImageFit;
use fission::prelude::*;

pub(super) struct TavernFlourish;

impl From<TavernFlourish> for Widget {
    fn from(_: TavernFlourish) -> Self {
        Image::asset("/assets/tavern-flourish.png")
            .size(78.0, 26.0)
            .fit(ImageFit::Contain)
            .into()
    }
}

pub(super) struct LandingPortrait {
    pub side_width: f32,
    pub viewport_height: f32,
}

impl From<LandingPortrait> for Widget {
    fn from(portrait: LandingPortrait) -> Self {
        // The asset already contains the left half of the supplied illustration.
        const PORTRAIT_RATIO: f32 = 936.0 / 2400.0;
        let width = portrait
            .side_width
            .min(portrait.viewport_height * PORTRAIT_RATIO);
        let height = width / PORTRAIT_RATIO;
        Positioned {
            right: Some(0.0),
            top: Some(0.0),
            width: Some(width),
            height: Some(height),
            child: Some(
                Image::asset("/assets/tavern-portrait.png")
                    .size(width, height)
                    .fit(ImageFit::Contain)
                    .into(),
            ),
            ..Default::default()
        }
        .into()
    }
}
