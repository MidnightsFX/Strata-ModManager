use super::on_core;
use strata_core::common::bepinex::{local, SourceStatus};
use strata_core::common::bepinex::commands as bepinex;
use strata_core::common::bepinex::commands::{Imported, Init, LinkInfo, LocalFolder, LocalRequest, ProfileView, SourceLinkInfo, Synced};
use strata_core::common::bepinex::game::{Env, LaunchOptions};
use strata_core::common::bepinex::profile::Profile;
use strata_core::common::bepinex::r2code::R2CodePlan;
use strata_core::common::bepinex::scan::Scan;
use strata_core::common::bepinex::settings::Settings;
use strata_core::common::game::GameId;
use strata_core::common::import::OtherProfile;
use strata_core::common::mods::InstallResult;
use strata_core::modpack::ShareRequest;
use strata_core::sources::FoundListing;
use strata_core::sources::search::{Page, Query};
use strata_core::util::Res;
use tauri::AppHandle;

#[tauri::command]
pub async fn bepinex_init(app: AppHandle, game: GameId) -> Res<Init> {
    on_core(app, move |app| bepinex::init(app, game)).await
}

#[tauri::command]
pub async fn bepinex_refresh_sources(app: AppHandle, game: GameId, force: bool) -> Res<Vec<SourceStatus>> {
    on_core(app, move |app| bepinex::refresh_sources(app, game, force)).await
}

#[tauri::command]
pub async fn bepinex_save_settings(app: AppHandle, game: GameId, settings: Settings) -> Res<Env> {
    on_core(app, move |app| bepinex::save_settings(app, game, settings)).await
}

#[tauri::command]
pub async fn bepinex_update_profile(app: AppHandle, game: GameId, id: String, launch: LaunchOptions, notes: String) -> Res<Profile> {
    on_core(app, move |app| bepinex::update_profile(app, game, id, launch, notes)).await
}

#[tauri::command]
pub async fn bepinex_install_loader(app: AppHandle, game: GameId, id: String) -> Res<InstallResult> {
    on_core(app, move |app| bepinex::install_loader(app, game, id)).await
}

#[tauri::command]
pub async fn bepinex_search(app: AppHandle, game: GameId, id: String, query: Query) -> Res<Page> {
    on_core(app, move |app| bepinex::search(app, game, id, query)).await
}

#[tauri::command]
pub async fn bepinex_local_readme(app: AppHandle, game: GameId, id: String, key: String, kind: String) -> Res<Option<String>> {
    on_core(app, move |app| bepinex::local_readme(app, game, id, key, kind)).await
}

#[tauri::command]
pub async fn bepinex_clean_cache(app: AppHandle, game: GameId) -> Res<(usize, u64)> {
    on_core(app, move |app| bepinex::clean_cache(app, game)).await
}

#[tauri::command]
pub async fn bepinex_launch_command(app: AppHandle, game: GameId, id: String, vanilla: bool, own: Option<LaunchOptions>, defaults: Option<LaunchOptions>) -> Res<String> {
    on_core(app, move |app| bepinex::launch_command(app, game, id, vanilla, own, defaults)).await
}

#[tauri::command]
pub async fn bepinex_get_profile(app: AppHandle, game: GameId, id: String) -> Res<Profile> {
    on_core(app, move |app| bepinex::get_profile(app, game, id)).await
}

#[tauri::command]
pub async fn bepinex_restore_vanilla(app: AppHandle, game: GameId) -> Res<Vec<String>> {
    on_core(app, move |app| bepinex::restore_vanilla(app, game)).await
}

#[tauri::command]
pub async fn bepinex_console(app: AppHandle, game: GameId, id: String) -> Res<Option<bool>> {
    on_core(app, move |app| bepinex::console(app, game, id)).await
}

#[tauri::command]
pub async fn bepinex_set_console(app: AppHandle, game: GameId, id: String, on: bool) -> Res<()> {
    on_core(app, move |app| bepinex::set_console(app, game, id, on)).await
}

#[tauri::command]
pub async fn bepinex_local_packages(app: AppHandle, game: GameId) -> Res<Vec<LocalFolder>> {
    on_core(app, move |app| bepinex::local_packages(app, game)).await
}

#[tauri::command]
pub async fn bepinex_link_local(app: AppHandle, game: GameId, id: String, req: LocalRequest) -> Res<InstallResult> {
    on_core(app, move |app| bepinex::link_local(app, game, id, req)).await
}

#[tauri::command]
pub async fn bepinex_sync_linked(app: AppHandle, game: GameId, id: String) -> Res<Synced> {
    on_core(app, move |app| bepinex::sync_linked(app, game, id)).await
}

#[tauri::command]
pub async fn bepinex_inspect_file(app: AppHandle, game: GameId, path: String) -> Res<local::Inspection> {
    on_core(app, move |app| bepinex::inspect_file(app, game, path)).await
}

#[tauri::command]
pub async fn bepinex_install_file(app: AppHandle, game: GameId, id: String, path: String) -> Res<InstallResult> {
    on_core(app, move |app| bepinex::install_file(app, game, id, path)).await
}

#[tauri::command]
pub async fn bepinex_adopt(app: AppHandle, game: GameId, id: String, key: String) -> Res<Scan> {
    on_core(app, move |app| bepinex::adopt(app, game, id, key)).await
}

#[tauri::command]
pub async fn bepinex_test_source(base: String, community: String) -> Res<FoundListing> {
    bepinex::test_source(base, community)
}

#[tauri::command]
pub async fn bepinex_source_link_info(app: AppHandle, game: GameId, link: String) -> Res<SourceLinkInfo> {
    on_core(app, move |app| bepinex::source_link_info(app, game, link)).await
}

#[tauri::command]
pub async fn bepinex_other_profiles(app: AppHandle, game: GameId) -> Res<Vec<OtherProfile>> {
    on_core(app, move |app| bepinex::other_profiles(app, game)).await
}

#[tauri::command]
pub async fn bepinex_import_folder(app: AppHandle, game: GameId, path: String, name: String) -> Res<ProfileView> {
    on_core(app, move |app| bepinex::import_folder(app, game, path, name)).await
}

#[tauri::command]
pub async fn bepinex_import_r2z(app: AppHandle, game: GameId, path: String, name: String) -> Res<Imported> {
    on_core(app, move |app| bepinex::import_r2z(app, game, path, name)).await
}

#[tauri::command]
pub async fn bepinex_import_code(app: AppHandle, game: GameId, code: String, name: String) -> Res<Imported> {
    on_core(app, move |app| bepinex::import_code(app, game, code, name)).await
}

#[tauri::command]
pub async fn bepinex_export_r2z(app: AppHandle, game: GameId, id: String, path: String) -> Res<usize> {
    on_core(app, move |app| bepinex::export_r2z(app, game, id, path)).await
}

#[tauri::command]
pub async fn bepinex_r2_code_plan(app: AppHandle, game: GameId, request: ShareRequest) -> Res<R2CodePlan> {
    on_core(app, move |app| bepinex::r2_code_plan(app, game, request)).await
}

#[tauri::command]
pub async fn bepinex_make_r2_code(app: AppHandle, game: GameId, request: ShareRequest) -> Res<String> {
    on_core(app, move |app| bepinex::make_r2_code(app, game, request)).await
}

#[tauri::command]
pub async fn bepinex_nexus_link_info(app: AppHandle, game: GameId, link: String) -> Res<LinkInfo> {
    on_core(app, move |app| bepinex::nexus_link_info(app, game, link)).await
}

#[tauri::command]
pub async fn bepinex_nexus_install(app: AppHandle, game: GameId, id: String, mod_id: u64, file_id: u64, link: Option<String>) -> Res<InstallResult> {
    on_core(app, move |app| bepinex::nexus_install(app, game, id, mod_id, file_id, link)).await
}
