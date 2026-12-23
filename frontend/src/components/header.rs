use crate::state::chat_engine::ChatEngine;
use api_bot_shared::{ProviderId, MAX_SUMMARY_CHARS};
use leptos::prelude::*;

#[component]
pub fn Header(engine: ChatEngine) -> impl IntoView {
    let active_provider = engine.active_provider;
    let is_streaming = engine.is_streaming;
    let is_switching = engine.is_switching;
    let is_summarizing = engine.is_summarizing;
    let status_badge = engine.status_badge;
    let last_latency = engine.last_latency_ms;
    let rolling_ctx = engine.rolling_context;
    let settings = engine.settings;
    let current_user = engine.current_user;
    let firebase_enabled = engine.firebase_enabled;
    let sidebar_open = engine.sidebar_open;
    let session_saving = engine.session_saving;
    let messages = engine.messages;

    let engine_switch = engine.clone();
    let on_provider_change = move |ev: web_sys::Event| {
        let val = event_target_value(&ev);
        if let Some(target) = ProviderId::from_slug(&val) {
            engine_switch.switch_provider_manual(target);
        }
    };

    let engine_clear = engine.clone();
    let engine_save = engine.clone();
    let engine_signin = engine.clone();
    let engine_signout = engine.clone();
    let on_save = Callback::new(move |_| engine_save.save_current_session());
    let on_signin = Callback::new(move |_| engine_signin.sign_in_google());
    let on_signout = Callback::new(move |_| engine_signout.sign_out_google());
    let engine_settings = engine;

    view! {
        <header class="safe-top flex-none border-b border-zinc-800/80 bg-[#09090b]/95 backdrop-blur-md z-20">
            <div class="max-w-5xl mx-auto px-3 sm:px-6 py-2.5 flex items-center justify-between gap-2">
                // Brand + Sidebar Toggle + Provider Status
                <div class="flex items-center gap-2 sm:gap-2.5 min-w-0">
                    <button
                        type="button"
                        title="Toggle saved sessions"
                        aria-label="Toggle saved sessions sidebar"
                        class="min-h-[44px] min-w-[44px] inline-flex items-center justify-center rounded-lg border border-zinc-800 bg-zinc-900/90 text-zinc-200 hover:bg-zinc-800 transition-colors shrink-0"
                        on:click=move |_| sidebar_open.update(|open| *open = !*open)
                    >
                        <span aria-hidden="true">"☰"</span>
                    </button>
                    <div class="hidden sm:flex items-center justify-center w-9 h-9 rounded-lg bg-indigo-600/20 border border-indigo-500/40 text-indigo-300 font-bold text-sm shrink-0">
                        "AB"
                    </div>
                    <div class="min-w-0">
                        <div class="flex items-center gap-2">
                            <h1 class="text-sm sm:text-base font-semibold tracking-tight text-zinc-100 truncate">
                                "API BOT"
                            </h1>
                            <span class="hidden sm:inline-flex items-center rounded-full bg-emerald-500/10 border border-emerald-500/30 px-2 py-0.5 text-[11px] font-medium text-emerald-300">
                                "Zero-History Failover"
                            </span>
                        </div>
                        <div class="hidden lg:flex items-center gap-3 text-xs text-zinc-400 mt-0.5">
                            <span>
                                {move || {
                                    let p = active_provider.get();
                                    let m = settings.get().effective_model(p);
                                    format!("{} ({m})", p.display_name())
                                }}
                            </span>
                            <span class="text-zinc-700">"•"</span>
                            <span>
                                {move || match last_latency.get() {
                                    Some(ms) => format!("Latency: {ms} ms"),
                                    None => String::from("Latency: —"),
                                }}
                            </span>
                            <span class="text-zinc-700">"•"</span>
                            <span class=move || {
                                if is_summarizing.get() {
                                    "text-amber-300 animate-pulse"
                                } else {
                                    "text-zinc-400"
                                }
                            }>
                                {move || {
                                    let count = rolling_ctx.get().summary_chars();
                                    if is_summarizing.get() {
                                        format!("Compressing context ({count}/{MAX_SUMMARY_CHARS})...")
                                    } else {
                                        format!("Summary: {count}/{MAX_SUMMARY_CHARS} chars")
                                    }
                                }}
                            </span>
                        </div>
                    </div>
                </div>

                // Controls: Provider Selector + Clear + Settings Drawer Trigger
                <div class="flex items-center gap-1.5 sm:gap-2 shrink-0">
                    <label class="sr-only" for="provider-select">"Active Provider"</label>
                    <select
                        id="provider-select"
                        class="min-h-[44px] max-w-[140px] sm:max-w-[200px] rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 text-xs sm:text-sm text-zinc-100 focus:outline-none focus:ring-2 focus:ring-indigo-500 disabled:opacity-50"
                        prop:value=move || active_provider.get().as_slug()
                        disabled=move || is_switching.get()
                        on:change=on_provider_change
                    >
                        {ProviderId::ALL
                            .into_iter()
                            .map(|p| {
                                view! {
                                    <option value=p.as_slug() selected=move || active_provider.get() == p>
                                        {p.display_name()}
                                    </option>
                                }
                            })
                            .collect_view()}
                    </select>

                    <button
                        type="button"
                        title="New chat"
                        aria-label="New chat"
                        class="min-h-[44px] min-w-[44px] inline-flex items-center justify-center rounded-lg border border-zinc-800 bg-zinc-900/80 px-2.5 text-xs font-medium text-zinc-300 hover:bg-zinc-800 hover:text-white transition-colors"
                        on:click=move |_| engine_clear.clear_chat()
                    >
                        <span class="hidden sm:inline">"Clear"</span>
                        <span class="sm:hidden" aria-hidden="true">"↺"</span>
                    </button>

                    <button
                        type="button"
                        title="Settings & Summary Inspector"
                        aria-label="Settings and Summary Inspector"
                        class="min-h-[44px] min-w-[44px] inline-flex items-center justify-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-900 px-3 text-xs sm:text-sm font-medium text-zinc-200 hover:bg-zinc-800 hover:text-white transition-colors"
                        on:click=move |_| engine_settings.settings_open.set(true)
                    >
                        <span aria-hidden="true">"⚙"</span>
                        <span class="hidden sm:inline">"Settings"</span>
                    </button>

                    // Auth & Cloud Save Controls
                    {move || {
                        if let Some(user) = current_user.get() {
                            let display = user
                                .display_name
                                .clone()
                                .or_else(|| user.email.clone())
                                .unwrap_or_else(|| String::from("User"));
                            let initial = display.chars().next().unwrap_or('U').to_string();
                            let photo = user.photo_url.clone();
                            view! {
                                <div class="flex items-center gap-1.5">
                                    <button
                                        type="button"
                                        title="Save session to Firestore"
                                        aria-label="Save session"
                                        disabled=move || session_saving.get() || messages.get().is_empty()
                                        class="hidden md:inline-flex min-h-[44px] items-center justify-center rounded-lg border border-indigo-500/40 bg-indigo-600/20 hover:bg-indigo-600/30 disabled:opacity-40 px-2.5 text-xs font-medium text-indigo-200 transition-colors"
                                        on:click=move |_| on_save.run(())
                                    >
                                        {move || if session_saving.get() { "Saving..." } else { "Save" }}
                                    </button>
                                    {if let Some(url) = photo {
                                        view! {
                                            <img
                                                src=url
                                                alt=display.clone()
                                                class="w-9 h-9 rounded-full border border-zinc-700 object-cover hidden sm:block"
                                            />
                                        }.into_any()
                                    } else {
                                        view! {
                                            <div
                                                title=display.clone()
                                                class="hidden sm:flex w-9 h-9 rounded-full bg-indigo-600/30 border border-indigo-500/40 items-center justify-center text-xs font-semibold text-indigo-200"
                                            >
                                                {initial}
                                            </div>
                                        }.into_any()
                                    }}
                                    <button
                                        type="button"
                                        class="min-h-[44px] inline-flex items-center justify-center rounded-lg border border-zinc-700 bg-zinc-900 hover:bg-zinc-800 px-2.5 text-xs font-medium text-zinc-200 transition-colors"
                                        on:click=move |_| on_signout.run(())
                                    >
                                        "Sign Out"
                                    </button>
                                </div>
                            }.into_any()
                        } else if firebase_enabled.get() {
                            view! {
                                <button
                                    type="button"
                                    class="min-h-[44px] inline-flex items-center justify-center rounded-lg bg-indigo-600 hover:bg-indigo-500 px-3 text-xs font-semibold text-white transition-colors"
                                    on:click=move |_| on_signin.run(())
                                >
                                    <span class="hidden sm:inline">"Sign in with Google"</span>
                                    <span class="sm:hidden">"Sign In"</span>
                                </button>
                            }.into_any()
                        } else {
                            view! {
                                <span class="hidden md:inline-flex items-center rounded-lg border border-zinc-800 bg-zinc-900/70 px-2.5 py-1.5 text-[11px] text-zinc-400">
                                    "Guest"
                                </span>
                            }.into_any()
                        }
                    }}
                </div>
            </div>

            // Live Provider Switch / Streaming Status Badge
            <Show when=move || status_badge.get().is_some() || is_streaming.get()>
                <div class="border-t border-zinc-800/70 bg-zinc-900/90 px-3 sm:px-6 py-1.5">
                    <div class="max-w-5xl mx-auto flex items-center justify-between text-xs">
                        {move || {
                            if let Some(badge) = status_badge.get() {
                                view! {
                                    <span class="inline-flex items-center gap-2 font-medium text-amber-300">
                                        <span class="inline-block w-2 h-2 rounded-full bg-amber-400 animate-ping"></span>
                                        {badge}
                                    </span>
                                }.into_any()
                            } else if is_streaming.get() {
                                view! {
                                    <span class="inline-flex items-center gap-2 text-indigo-300">
                                        <span class="inline-block w-2 h-2 rounded-full bg-indigo-400 animate-pulse"></span>
                                        {format!("Streaming via {}...", active_provider.get().display_name())}
                                    </span>
                                }.into_any()
                            } else {
                                view! { <span></span> }.into_any()
                            }
                        }}
                        <span class="lg:hidden text-[11px] text-zinc-400">
                            {move || format!("Summary {}/{}", rolling_ctx.get().summary_chars(), MAX_SUMMARY_CHARS)}
                        </span>
                    </div>
                </div>
            </Show>
        </header>
    }
}
