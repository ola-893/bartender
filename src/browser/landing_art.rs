use fission::op::{ImageAlignment, ImageFit};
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
        // The reference shows the left side of the face against the right edge.
        // Keep the same crop as the artwork scales to the available side space.
        const HALF_PORTRAIT_RATIO: f32 = 0.39;
        let width = portrait
            .side_width
            .min(portrait.viewport_height * HALF_PORTRAIT_RATIO);
        let height = width / HALF_PORTRAIT_RATIO;
        Positioned {
            right: Some(0.0),
            top: Some(0.0),
            width: Some(width),
            height: Some(height),
            child: Some(
                Image::asset("/assets/tavern-portrait.png")
                    .size(width, height)
                    .fit(ImageFit::Cover)
                    .alignment(ImageAlignment::CenterStart)
                    .into(),
            ),
            ..Default::default()
        }
        .into()
    }
}
