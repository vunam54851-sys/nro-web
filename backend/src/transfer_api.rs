use super::*;
use nro_core::account_transfer;

#[derive(Deserialize)]
pub(super) struct ExportInput {
    #[serde(default)]
    ids: Vec<String>,
}

pub(super) async fn export_accounts(
    State(state): State<AppState>,
    Json(input): Json<ExportInput>,
) -> Result<Response> {
    let world = state.world.lock().await;
    let bundle =
        account_transfer::export(&world.stored.accounts, &world.stored.presets, &input.ids)
            .map_err(|e| bad(&e))?;
    let mut response = Json(bundle).into_response();
    response
        .headers_mut()
        .insert("cache-control", HeaderValue::from_static("no-store"));
    response.headers_mut().insert(
        "content-disposition",
        HeaderValue::from_static("attachment; filename=\"nro-accounts.json\""),
    );
    Ok(response)
}

#[derive(Deserialize)]
pub(super) struct ImportInput {
    // A string allows BOM-aware desktop exports and avoids echoing secret parse errors.
    json: String,
    #[serde(default)]
    preview: bool,
}

pub(super) async fn import_accounts(
    State(state): State<AppState>,
    Json(input): Json<ImportInput>,
) -> Result<Json<Value>> {
    let mut world = state.world.lock().await;
    let (accounts, presets, report, ids) = account_transfer::prepare_import(
        &input.json,
        &world.stored.accounts,
        &world.stored.presets,
    )
    .map_err(|e| bad(&e))?;
    let mut next = world.stored.clone();
    next.accounts = accounts;
    next.presets = presets;
    for preset in next.presets.presets.values() {
        validate_settings(&preset.settings)?;
    }
    for account in &next.accounts.accounts {
        validate_account(account, &next)?;
    }
    if !input.preview {
        let replaced: Vec<_> = ids.iter().cloned().collect();
        ensure_not_reserved(&world, &replaced)?;
        for id in &replaced {
            next.auto_restart_intents.remove(id);
        }
        next.promote_auto_restart_policies();
        save(&state, &next).await?;
        for id in &replaced {
            world.auto_restart_dispatched.remove(id);
        }
        let store = next.core();
        for account in &store.accounts_file.accounts {
            if ids.contains(&account.id) {
                let mut offline = account.clone();
                offline.auto_connect = false;
                world.manager.add_account(offline, &store);
            } else {
                world.manager.send(
                    &account.id,
                    AccountCommand::UpdateAccountInfo {
                        new_config: account.clone(),
                        new_endpoint: store.resolve_server(&account.server).unwrap(),
                    },
                );
                world.manager.send(
                    &account.id,
                    AccountCommand::UpdateSettings {
                        settings: store.effective_settings(account),
                        preset_name: Some(account.preset.clone()),
                    },
                );
            }
        }
        world.stored = next;
    }
    Ok(Json(
        json!({"ok":true,"preview":input.preview,"report":report}),
    ))
}
