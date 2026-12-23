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
    let auth_menu_open = RwSignal::new(false);
    let provider_menu_open = RwSignal::new(false);

    let engine_switch = engine.clone();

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
                    <div
                        class="relative"
                        on:keydown=move |ev: web_sys::KeyboardEvent| {
                            if ev.key() == "Escape" {
                                provider_menu_open.set(false);
                            }
                        }
                    >
                        <button
                        type="button"
                        title="Active provider"
                        aria-label="Active provider"
                        aria-haspopup="menu"
                        aria-controls="provider-menu"
                        aria-expanded=move || if provider_menu_open.get() { "true" } else { "false" }
                        class="min-h-[44px] w-[108px] sm:w-[200px] inline-flex items-center justify-between gap-2 rounded-xl border border-zinc-700/80 bg-zinc-900/90 px-2.5 sm:px-3 text-[11px] sm:text-sm font-medium text-zinc-100 shadow-sm transition-colors hover:border-zinc-600 hover:bg-zinc-800/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-indigo-500/70 disabled:cursor-not-allowed disabled:opacity-50"
                        disabled=move || is_switching.get()
                        on:click=move |_| provider_menu_open.update(|open| *open = !*open)
                    >
                        <span class="hidden truncate sm:inline">
                            {move || active_provider.get().display_name()}
                        </span>
                        <span class="truncate sm:hidden">
                            {move || active_provider.get().short_name()}
                        </span>
                        <span aria-hidden="true" class="shrink-0 text-zinc-400">"⌄"</span>
                    </button>
                    <Show when=move || provider_menu_open.get()>
                        <div
                            id="provider-menu"
                            role="menu"
                            aria-label="Choose active provider"
                            class="absolute left-0 right-auto top-full z-50 mt-2 w-72 max-w-[calc(100vw-1.5rem)] overflow-hidden rounded-2xl border border-zinc-700/80 bg-[#111115]/95 p-2 shadow-2xl ring-1 ring-white/5 backdrop-blur-xl sm:left-auto sm:right-0"
                        >
                            <div class="px-3 pb-2 pt-1.5">
                                <div class="text-[11px] font-semibold uppercase tracking-[0.14em] text-zinc-500">
                                    "AI provider"
                                </div>
                                <div class="mt-1 text-xs text-zinc-400">
                                    "Choose the model service for this chat."
                                </div>
                            </div>
                            <div class="space-y-1 border-t border-zinc-800/80 pt-2">
                                {ProviderId::ALL
                                    .into_iter()
                                    .map(|provider| {
                                        let name = provider.display_name();
                                        let engine_switch = engine_switch.clone();
                                        view! {
                                            <button
                                                type="button"
                                                role="menuitemradio"
                                                aria-checked=move || {
                                                    if active_provider.get() == provider { "true" } else { "false" }
                                                }
                                                class=move || {
                                                    if active_provider.get() == provider {
                                                        "min-h-[44px] w-full inline-flex items-center justify-between gap-3 rounded-xl bg-indigo-500/15 px-3 text-left text-xs sm:text-sm font-medium text-indigo-100 ring-1 ring-inset ring-indigo-400/20 transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-indigo-400"
                                                    } else {
                                                        "min-h-[44px] w-full inline-flex items-center justify-between gap-3 rounded-xl px-3 text-left text-xs sm:text-sm font-medium text-zinc-300 transition-colors hover:bg-zinc-800/80 hover:text-zinc-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-indigo-500/70"
                                                    }
                                                }
                                                on:click=move |_| {
                                                    engine_switch.switch_provider_manual(provider);
                                                    provider_menu_open.set(false);
                                                }
                                            >
                                                <span class="truncate">{name}</span>
                                                {if active_provider.get() == provider {
                                                    view! { <span aria-hidden="true" class="text-indigo-300">"✓"</span> }.into_any()
                                                } else {
                                                    view! { <span class="w-3"></span> }.into_any()
                                                }}
                                            </button>
                                        }
                                    })
                                    .collect_view()}
                            </div>
                        </div>
                    </Show>
                    </div>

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
                    <div class="flex items-center gap-1.5">
                        <Show when=move || current_user.get().is_some()>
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
                        </Show>
                        <div
                            class="relative"
                            on:keydown=move |ev: web_sys::KeyboardEvent| {
                                if ev.key() == "Escape" {
                                    auth_menu_open.set(false);
                                }
                            }
                        >
                            <button
                                type="button"
                                title="Account options"
                                aria-label="Account options"
                                aria-haspopup="menu"
                                aria-controls="auth-menu"
                                aria-expanded=move || if auth_menu_open.get() { "true" } else { "false" }
                                class="min-h-[44px] min-w-[44px] max-w-[140px] sm:max-w-[180px] inline-flex items-center justify-center gap-2 rounded-xl border border-zinc-700/80 bg-zinc-900/90 px-2.5 sm:px-3 text-xs sm:text-sm font-medium text-zinc-200 shadow-sm transition-colors hover:border-zinc-600 hover:bg-zinc-800/90 hover:text-white focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-indigo-500/70 active:scale-[0.98]"
                                on:click=move |_| auth_menu_open.update(|open| *open = !*open)
                            >
                                {move || {
                                    if let Some(user) = current_user.get() {
                                        let display = user
                                            .display_name
                                            .or(user.email)
                                            .unwrap_or_else(|| String::from("User"));
                                        if let Some(photo) = user.photo_url {
                                            view! {
                                                <img
                                                    src=photo
                                                    alt=""
                                                    class="h-6 w-6 shrink-0 rounded-full border border-zinc-700 object-cover"
                                                />
                                            }
                                            .into_any()
                                        } else {
                                            let initial = display.chars().next().unwrap_or('U').to_string();
                                            view! {
                                                <span class="h-6 w-6 shrink-0 rounded-full bg-indigo-600/20 border border-indigo-500/40 inline-flex items-center justify-center text-[10px] font-semibold text-indigo-200">
                                                    {initial}
                                                </span>
                                            }
                                            .into_any()
                                        }
                                    } else {
                                        view! {
                                            <span class="h-6 w-6 shrink-0 rounded-full bg-indigo-500/15 inline-flex items-center justify-center text-[11px] font-bold text-indigo-300">
                                                "G"
                                            </span>
                                        }
                                        .into_any()
                                    }
                                }}
                                <span class="truncate">
                                    {move || {
                                        current_user
                                            .get()
                                            .map(|user| {
                                                user.display_name
                                                    .or(user.email)
                                                    .unwrap_or_else(|| String::from("User"))
                                            })
                                            .unwrap_or_else(|| String::from("Guest"))
                                    }}
                                </span>
                                <span aria-hidden="true">"▾"</span>
                            </button>
                            <Show when=move || auth_menu_open.get()>
                                <div
                                    id="auth-menu"
                                    role="menu"
                                    aria-label="Account menu"
                                    class="absolute right-0 top-full z-50 mt-2 w-72 max-w-[calc(100vw-1.5rem)] overflow-hidden rounded-2xl border border-zinc-700/80 bg-[#111115]/95 shadow-2xl ring-1 ring-white/5 backdrop-blur-xl"
                                >
                                    {move || {
                                        if let Some(user) = current_user.get() {
                                            let account_name = user
                                                .display_name
                                                .or(user.email)
                                                .unwrap_or_else(|| String::from("Signed-in user"));
                                            view! {
                                                <div class="flex items-center gap-3 border-b border-zinc-800/80 px-4 py-4">
                                                    <div class="h-10 w-10 shrink-0 rounded-xl border border-indigo-500/30 bg-indigo-500/10 inline-flex items-center justify-center text-sm font-semibold text-indigo-200">
                                                        {account_name.chars().next().unwrap_or('U').to_string()}
                                                    </div>
                                                    <div class="min-w-0 flex-1">
                                                        <div class="text-sm font-semibold text-zinc-100 truncate">
                                                            {account_name}
                                                        </div>
                                                        <div class="mt-1 inline-flex items-center gap-1.5 text-[11px] text-zinc-400">
                                                            <span class="h-1.5 w-1.5 rounded-full bg-emerald-400"></span>
                                                            "Google account"
                                                        </div>
                                                    </div>
                                                </div>
                                                <div class="p-2">
                                                <button
                                                    type="button"
                                                    role="menuitem"
                                                    class="group w-full min-h-[52px] inline-flex items-center gap-3 rounded-xl px-3 text-left text-sm font-medium text-zinc-200 transition-colors hover:bg-zinc-800/80 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-indigo-500/70"
                                                    on:click=move |_| {
                                                        auth_menu_open.set(false);
                                                        on_signout.run(());
                                                    }
                                                >
                                                    <span class="h-8 w-8 inline-flex items-center justify-center rounded-lg border border-zinc-700 bg-zinc-800/80 text-zinc-300 transition-colors group-hover:border-rose-500/30 group-hover:bg-rose-500/10 group-hover:text-rose-300">
                                                        <span aria-hidden="true">"↗"</span>
                                                    </span>
                                                    <span class="flex-1">
                                                        <span class="block">"Sign out"</span>
                                                        <span class="mt-0.5 block text-[11px] font-normal text-zinc-500">
                                                            "End this account session"
                                                        </span>
                                                    </span>
                                                </button>
                                                </div>
                                            }
                                            .into_any()
                                        } else if firebase_enabled.get() {
                                            view! {
                                                <div class="border-b border-zinc-800/80 px-4 py-4">
                                                    <div class="text-sm font-semibold text-zinc-100">
                                                        "Welcome to API BOT"
                                                    </div>
                                                    <p class="mt-1 text-xs leading-relaxed text-zinc-400">
                                                        "Sign in to save and resume sessions across devices."
                                                    </p>
                                                </div>
                                                <div class="p-2">
                                                    <button
                                                        type="button"
                                                        role="menuitem"
                                                        class="group w-full min-h-[56px] inline-flex items-center gap-3 rounded-xl px-3 text-left text-sm font-medium text-zinc-100 transition-colors hover:bg-zinc-800/80 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-indigo-500/70"
                                                        on:click=move |_| {
                                                            auth_menu_open.set(false);
                                                            on_signin.run(());
                                                        }
                                                    >
                                                        <span class="h-9 w-9 shrink-0 inline-flex items-center justify-center rounded-xl border border-indigo-500/30 bg-indigo-500/10 text-sm font-bold text-indigo-200">
                                                            "G"
                                                        </span>
                                                        <span class="flex-1">
                                                            <span class="block">"Continue with Google"</span>
                                                            <span class="mt-0.5 block text-[11px] font-normal text-zinc-500">
                                                                "Secure sign-in with your Google account"
                                                            </span>
                                                        </span>
                                                        <span aria-hidden="true" class="text-zinc-500 transition-colors group-hover:text-indigo-300">
                                                            "→"
                                                        </span>
                                                    </button>
                                                </div>
                                            }
                                            .into_any()
                                        } else {
                                            view! {
                                                <div class="flex items-start gap-3 px-4 py-4">
                                                    <span class="h-9 w-9 shrink-0 inline-flex items-center justify-center rounded-xl border border-amber-400/20 bg-amber-400/10 text-amber-300">
                                                        <span aria-hidden="true">"i"</span>
                                                    </span>
                                                    <div class="min-w-0">
                                                        <div class="text-sm font-semibold text-zinc-100">
                                                            "Guest mode"
                                                        </div>
                                                        <p class="mt-1 text-xs leading-relaxed text-zinc-400">
                                                            "Firebase is not configured, so Google sign-in is unavailable. Your chat remains available without an account."
                                                        </p>
                                                    </div>
                                                </div>
                                            }
                                            .into_any()
                                        }
                                    }}
                                </div>
                            </Show>
                        </div>
                    </div>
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
