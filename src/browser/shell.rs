use fission::op::{AlignItems, JustifyContent};
use fission::prelude::*;
use fission::widgets::Router;

use super::activity::Chalkboard;
use super::cellar::Cellar;
use super::landing_art::{LandingIllustration, TavernFlourish};
use super::screen::{action, tr, OrderPanel, DISPLAY_FAMILY};
use super::tavern::*;
use super::*;
use crate::intent::LOCAL;

#[derive(Clone)]
pub struct BartenderScreen;

impl From<BartenderScreen> for Widget {
    fn from(_: BartenderScreen) -> Self {
        let (ctx, view) = fission::build::current::<AppState>();
        ctx.register::<Started, _>(reduce!(started));
        ctx.register::<MarketLoaded, _>(reduce!(market_loaded));
        ctx.register::<MarketFailed, _>(reduce!(market_failed));
        ctx.register::<WalletConnected, _>(reduce!(wallet_connected));
        ctx.register::<WalletFailed, _>(reduce!(wallet_failed));
        ctx.register::<Interpreted, _>(reduce!(interpreted));
        ctx.register::<InterpretFailed, _>(reduce!(interpret_failed));
        ctx.register::<Quoted, _>(reduce!(quoted));
        ctx.register::<QuoteFailed, _>(reduce!(quote_failed));
        ctx.register::<Exported, _>(reduce!(exported));
        ctx.register::<ExportFailed, _>(reduce!(export_failed));
        ctx.register::<WalletSubmitted, _>(reduce!(wallet_submitted));
        ctx.register::<SignatureFailed, _>(reduce!(signature_failed));
        ctx.register::<ReceiptChecked, _>(reduce!(receipt_checked));
        ctx.register::<ConfirmationFailed, _>(reduce!(confirmation_failed));
        ctx.register::<HistoryLoaded, _>(reduce!(history_loaded));
        ctx.register::<HistoryFailed, _>(reduce!(history_failed));
        ctx.register::<HistorySaveFailed, _>(reduce!(history_save_failed));
        ctx.register::<KegLoaded, _>(reduce!(keg_loaded));
        ctx.register::<KegFailed, _>(reduce!(keg_failed));
        ctx.register::<BalancesLoaded, _>(reduce!(balances_loaded));

        let theme = &view.env().theme.tokens;
        let (width, height) = viewport();
        let margin = if width < 600.0 {
            theme.spacing.m
        } else {
            theme.spacing.xl
        };
        let content_width = (width - 2.0 * margin).min(656.0);
        let narrow = width < 560.0;
        let illustrated_width = (width - 2.0 * margin).min(1280.0);
        let order_width = if illustrated_width >= 1060.0 {
            illustrated_width
        } else {
            content_width
        };
        let order_offset =
            (height * if narrow { 0.06 } else { 0.115 }).clamp(theme.spacing.l, 110.0);
        let conversation_height = (height
            - theme.spacing.l
            - theme.spacing.xl
            - theme.spacing.xxl
            - if narrow { 110.0 } else { 64.0 })
        .max(320.0);
        let route = view.env().current_route.pathname.trim_end_matches('/');
        let page = match route {
            "/chalkboard" => Page::Chalkboard,
            "/cellar" => Page::Cellar,
            _ => Page::Order,
        };
        let route_width = if page == Page::Order
            && view.state().conversation.is_empty()
            && matches!(view.state().stage, Stage::Draft)
        {
            order_width
        } else {
            content_width
        };
        let routes = Router::<AppState>::new()
            .with_path(view.env().current_route.pathname.clone())
            .route(Page::Order.path(), move || OrderPage {
                width: content_width,
                illustrated_width: order_width,
                offset: order_offset,
                conversation_height,
            })
            .route(Page::Chalkboard.path(), || Chalkboard)
            .route(Page::Cellar.path(), || Cellar)
            .not_found(move || OrderPage {
                width: content_width,
                illustrated_width: order_width,
                offset: order_offset,
                conversation_height,
            });
        Scroll {
            width: Some(width),
            height: Some(height),
            show_scrollbar: false,
            child: Some(
                Container::new(Column {
                    align_items: AlignItems::Center,
                    gap: Some(theme.spacing.xl),
                    children: widgets![
                        Masthead { page, narrow },
                        Container::new(routes).width(route_width),
                    ],
                    ..Default::default()
                })
                .width(width)
                .bg(theme.colors.background)
                .padding([margin, margin, theme.spacing.l, theme.spacing.xxl])
                .into(),
            ),
            ..Default::default()
        }
        .into()
    }
}

struct Masthead {
    page: Page,
    narrow: bool,
}

impl From<Masthead> for Widget {
    fn from(header: Masthead) -> Self {
        let (ctx, view) = fission::build::current::<AppState>();
        let theme = &view.env().theme.tokens;
        let wallet = action(
            if signer(view.state()).is_some() {
                "wallet"
            } else {
                "wallet_connect"
            },
            "nav-wallet",
            ctx.bind(Go(Page::Cellar), reduce!(go)),
            false,
            true,
        );
        let brand = Row {
            align_items: AlignItems::Center,
            gap: Some(theme.spacing.s),
            children: widgets![
                Image::asset("/assets/bartender-mark-mono.png").size(36.0, 36.0),
                Text::new(tr("title"))
                    .size(theme.typography.heading_size)
                    .family(DISPLAY_FAMILY)
                    .color(theme.colors.heading)
            ],
            ..Default::default()
        };
        let links = SemanticsRegion::new(Row {
            gap: Some(theme.spacing.xs),
            justify_content: JustifyContent::Center,
            children: widgets![
                nav_button(Page::Order, header.page, "nav_order", "nav-order"),
                nav_button(
                    Page::Chalkboard,
                    header.page,
                    "nav_chalkboard",
                    "nav-chalkboard"
                ),
                nav_button(Page::Cellar, header.page, "nav_cellar", "nav-cellar"),
            ],
            ..Default::default()
        })
        .label("Tavern navigation");
        let body: Widget = if header.narrow {
            Column {
                align_items: AlignItems::Center,
                gap: Some(theme.spacing.xs),
                children: widgets![
                    Row {
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        gap: Some(theme.spacing.m),
                        children: widgets![brand, wallet],
                        ..Default::default()
                    },
                    links,
                ],
                ..Default::default()
            }
            .into()
        } else {
            Row {
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                gap: Some(theme.spacing.s),
                children: widgets![brand, links, wallet],
                ..Default::default()
            }
            .into()
        };
        Container::new(body)
            .padding_all(theme.spacing.s)
            .bg(theme.colors.surface)
            .border(theme.colors.border, 1.0)
            .border_radius(theme.radii.large)
            .into()
    }
}

fn nav_button(page: Page, active: Page, label: &str, id: &str) -> Widget {
    let (ctx, view) = fission::build::current::<AppState>();
    let theme = &view.env().theme.tokens;
    Button {
        child: Some(
            Text::new(tr(label))
                .size(theme.typography.font_size_sm)
                .color(theme.colors.text_primary)
                .underline(active == page)
                .into(),
        ),
        on_press: Some(ctx.bind(Go(page), reduce!(go))),
        variant: ButtonVariant::Ghost,
        size: ComponentSize::Sm,
        ..Default::default()
    }
    .semantics_identifier(format!("bartender.{id}"))
    .into()
}

struct OrderPage {
    width: f32,
    illustrated_width: f32,
    offset: f32,
    conversation_height: f32,
}

impl From<OrderPage> for Widget {
    fn from(page: OrderPage) -> Self {
        let (_, view) = fission::build::current::<AppState>();
        let theme = &view.env().theme.tokens;
        let state = view.state();
        let mut children = Vec::new();
        let landing = state.conversation.is_empty() && matches!(state.stage, Stage::Draft);
        if landing {
            let network = match state.market.as_ref() {
                Some(market) if market.chain == LOCAL => "local",
                Some(_) => "onyx",
                None => "network_loading",
            };
            children.extend(widgets![
                Text::new(tr(network))
                    .size(theme.typography.font_size_xs)
                    .color(theme.colors.text_secondary),
                Text::new(tr("order_heading"))
                    .family(DISPLAY_FAMILY)
                    .size(if page.width < 500.0 {
                        theme.typography.heading1_size
                    } else {
                        theme.typography.display_md_size
                    })
                    .color(theme.colors.heading),
                TavernFlourish,
            ]);
        }
        children.push(
            Container::new(OrderPanel {
                width: page.width,
                conversation_height: page.conversation_height,
            })
            .width(page.width)
            .into(),
        );
        let column = Container::new(Column {
            gap: Some(theme.spacing.m),
            align_items: AlignItems::Center,
            children,
            ..Default::default()
        })
        .width(page.width);
        if landing {
            LandingIllustration {
                content: column.into(),
                content_width: page.width,
                width: page.illustrated_width,
                top: page.offset,
            }
            .into()
        } else {
            column.into()
        }
    }
}

fn viewport() -> (f32, f32) {
    let Some(window) = web_sys::window() else {
        return (960.0, 720.0);
    };
    let width = window.inner_width().ok().and_then(|width| width.as_f64());
    let height = window
        .inner_height()
        .ok()
        .and_then(|height| height.as_f64());
    (
        width.unwrap_or(960.0) as f32,
        height.unwrap_or(720.0) as f32,
    )
}
