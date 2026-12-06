use super::screen::translated;
use super::*;
use crate::models::ModelSource;
use fission::widgets::{
    SelectContent, SelectEntry, SelectLabel, SelectLayout, SelectOption, SelectTrigger,
};

pub(super) fn load_models(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if !state.loading_models {
        state.loading_models = true;
        ctx.effects
            .app(MODELS, ())
            .on_ok(ModelsLoaded.into())
            .on_err(ModelsFailed.into());
    }
}

#[fission_reducer(ModelsLoaded)]
pub(super) fn models_loaded(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.loading_models = false;
    state.model_list_error = false;
    state.models = ctx.input.job_ok(MODELS);
}

#[fission_reducer(ModelsFailed)]
pub(super) fn models_failed(state: &mut AppState) {
    state.loading_models = false;
    state.model_list_error = true;
}

#[fission_reducer(ToggleModels)]
fn toggle_models(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if matches!(state.stage, Stage::Draft) {
        state.model_menu_open = !state.model_menu_open;
        if state.model_menu_open {
            load_models(state, ctx);
        }
    }
}

#[fission_reducer(ChooseModel)]
fn choose_model(state: &mut AppState, choice: ModelSelection) {
    if matches!(state.stage, Stage::Draft)
        && state
            .models
            .as_ref()
            .is_some_and(|models| models.contains(&choice))
    {
        state.model = Some(choice);
        state.model_menu_open = false;
    }
}

pub(super) struct ModelPicker;

impl From<ModelPicker> for Widget {
    fn from(_: ModelPicker) -> Self {
        let (ctx, view) = fission::build::current::<AppState>();
        let state = view.state();
        let env = view.env();
        let catalog = state.models.as_ref();
        let selected = state.model.as_ref().or_else(|| {
            catalog
                .filter(|models| models.contains(&models.default))
                .map(|models| &models.default)
        });
        let label = selected.map_or_else(
            || translated(env, "model_picker"),
            |model| display_name(&model.id),
        );
        let mut choices: Vec<_> = catalog
            .into_iter()
            .flat_map(|catalog| {
                catalog
                    .local
                    .iter()
                    .map(|id| (ModelSource::Local, id))
                    .chain(catalog.cloud.iter().map(|id| (ModelSource::Cloud, id)))
            })
            .collect();
        choices.sort_by_cached_key(|(_, id)| display_name(id).to_ascii_lowercase());
        let mut entries: Vec<_> = choices
            .into_iter()
            .map(|(source, id)| {
                let choice = ModelSelection {
                    source,
                    id: id.clone(),
                };
                SelectEntry::Item(
                    SelectOption::option(display_name(id), selected == Some(&choice))
                        .semantics_identifier(format!("bartender.model.{id}"))
                        .on_select(ctx.bind(ChooseModel(choice), reduce!(choose_model))),
                )
            })
            .collect();
        if entries.is_empty() || state.model_list_error {
            let key = if state.loading_models {
                "models_loading"
            } else if state.model_list_error {
                "models_load_failed"
            } else {
                "models_empty"
            };
            entries.push(SelectEntry::Label(SelectLabel::new(translated(env, key))));
        }
        SelectLayout::new(
            WidgetId::explicit("bartender.model-picker"),
            SelectTrigger::new(label)
                .size(ComponentSize::Sm)
                .disabled(!matches!(state.stage, Stage::Draft))
                .semantics_identifier("bartender.model-picker"),
            SelectContent::new(entries).max_height(315.0),
        )
        .width(248.0)
        .open(state.model_menu_open)
        .on_toggle(ctx.bind(ToggleModels, reduce!(toggle_models)))
        .into()
    }
}

fn display_name(id: &str) -> String {
    let label = id.rsplit('/').next().unwrap_or(id);
    let label = label.split_once("-GGUF:").map_or(label, |(name, _)| name);
    label.char_indices().nth(21).map_or_else(
        || label.to_owned(),
        |(end, _)| format!("{}…", &label[..end]),
    )
}
