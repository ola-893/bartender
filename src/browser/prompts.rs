use super::screen::{tr, translated};
use super::tavern::{go, Go, Page};
use super::*;
use fission::op::{FlexWrap, JustifyContent};

const TEMPLATES: &[(&str, &str)] = &[
    ("prompt_split", "example_split"),
    ("prompt_small", "example_small"),
    ("prompt_half", "example_half"),
    ("prompt_quarter", "example_quarter"),
    ("prompt_keep_more", "example_keep_more"),
    ("prompt_minimum", "example_minimum"),
    ("prompt_recipient", "example_recipient"),
    ("prompt_split_size", "example_split_size"),
];

#[fission_reducer(ChoosePrompt)]
fn choose_prompt(state: &mut AppState, draft: String) {
    if matches!(state.stage, Stage::Draft) && state.conversation.is_empty() {
        state.text = draft;
        state.error = None;
    }
}

pub(super) struct StarterPrompts;

impl From<StarterPrompts> for Widget {
    fn from(_: StarterPrompts) -> Self {
        let (ctx, view) = fission::build::current::<AppState>();
        let state = view.state();
        let theme = &view.env().theme.tokens;
        let mut children = Vec::new();
        if let Some(market) = &state.market {
            for &(label, template) in TEMPLATES {
                let draft = translated(view.env(), template).replace("{token}", &market.symbol);
                children.push(chip(
                    label,
                    ctx.bind(ChoosePrompt(draft), reduce!(choose_prompt)),
                ));
            }
        }
        if crate::networks::NATIVE_NETWORKS.contains(&crate::networks::Network::SolanaDevnet) {
            children.push(chip(
                "sol_prompt",
                ctx.bind(
                    ChoosePrompt(translated(view.env(), "sol_example")),
                    reduce!(choose_prompt),
                ),
            ));
        }
        if state.ibc.route.is_some() {
            children.push(chip(
                "ibc_title",
                ctx.bind(
                    ChoosePrompt(translated(view.env(), "ibc_example")),
                    reduce!(choose_prompt),
                ),
            ));
        }
        children.extend(widgets![
            super::cellar::Keg,
            chip("prompt_stashes", ctx.bind(Go(Page::Cellar), reduce!(go))),
            chip("prompt_recent", ctx.bind(Go(Page::Chalkboard), reduce!(go))),
        ]);
        Row {
            gap: Some(theme.spacing.xs),
            wrap: FlexWrap::Wrap,
            justify_content: JustifyContent::Center,
            children,
            ..Default::default()
        }
        .into()
    }
}

fn chip(label: &str, on_press: ActionEnvelope) -> Widget {
    Button {
        child: Some(Text::new(tr(label)).into()),
        on_press: Some(on_press),
        variant: ButtonVariant::Outline,
        size: ComponentSize::Sm,
        ..Default::default()
    }
    .semantics_identifier(format!("bartender.{label}"))
    .into()
}
