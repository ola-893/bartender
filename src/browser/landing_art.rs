use fission::op::{AlignItems, ImageFit, JustifyContent};
use fission::prelude::*;

use super::AppState;

pub(super) struct TavernFlourish;

impl From<TavernFlourish> for Widget {
    fn from(_: TavernFlourish) -> Self {
        Image::asset("/assets/tavern-flourish.png")
            .size(78.0, 26.0)
            .fit(ImageFit::Contain)
            .into()
    }
}

pub(super) struct LandingIllustration {
    pub content: Widget,
    pub content_width: f32,
    pub width: f32,
    pub top: f32,
}

impl From<LandingIllustration> for Widget {
    fn from(scene: LandingIllustration) -> Self {
        let (_, view) = fission::build::current::<AppState>();
        let spacing = &view.env().theme.tokens.spacing;
        let side = (scene.width - scene.content_width) / 2.0 - spacing.s;
        let body: Widget = if side >= 170.0 {
            let height = (side * 1.7).clamp(300.0, 390.0);
            Row {
                gap: Some(spacing.s),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                children: widgets![
                    Image::asset("/assets/tavern-dancer-left.png")
                        .size(side, height)
                        .fit(ImageFit::Contain),
                    scene.content,
                    Image::asset("/assets/tavern-dancer-right.png")
                        .size(side, height)
                        .fit(ImageFit::Contain),
                ],
                ..Default::default()
            }
            .into()
        } else {
            let width = (scene.content_width * 0.64).min(240.0);
            Column {
                gap: Some(spacing.m),
                align_items: AlignItems::Center,
                children: widgets![
                    scene.content,
                    Image::asset("/assets/tavern-dancers.png")
                        .size(width, width * 1.07)
                        .fit(ImageFit::Contain),
                ],
                ..Default::default()
            }
            .into()
        };
        Container::new(body)
            .width(scene.width)
            .padding([0.0, 0.0, scene.top, 0.0])
            .into()
    }
}
