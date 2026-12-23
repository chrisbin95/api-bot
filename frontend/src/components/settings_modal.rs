use crate::state::chat_engine::ChatEngine;
use api_bot_shared::{ProviderId, MAX_SUMMARY_CHARS, RECENT_WINDOW_MAX_CHARS};
use leptos::prelude::*;

#[component]
pub fn SettingsModal(engine: ChatEngine) -> impl IntoView {
    let settings_open = engine.settings_open;
    let rolling_ctx = engine.rolling_context;
    let completed_turns = engine.completed_turns;

    let draft_groq_key = RwSignal::new(String::new());
    let draft_groq_model = RwSignal::new(String::new());
    let draft_gemini_key = RwSignal::new(String::new());
    let draft_gemini_model = RwSignal::new(String::new());
    let draft_openrouter_key = RwSignal::new(String::new());
    let draft_openrouter_model = RwSignal::new(String::new());
    let draft_custom_url = RwSignal::new(String::new());
    let draft_custom_key = RwSignal::new(String::new());
    let draft_custom_model = RwSignal::new(String::new());
    let saved_notice = RwSignal::new(false);

    let settings_sig = engine.settings;
    Effect::new(move |_| {
        if settings_open.get() {
            let s = settings_sig.get_untracked();
            draft_groq_key.set(s.groq_api_key);
            draft_groq_model.set(s.groq_model);
            draft_gemini_key.set(s.gemini_api_key);
            draft_gemini_model.set(s.gemini_model);
            draft_openrouter_key.set(s.openrouter_api_key);
            draft_openrouter_model.set(s.openrouter_model);
            draft_custom_url.set(s.custom_base_url);
            draft_custom_key.set(s.custom_api_key);
            draft_custom_model.set(s.custom_model);
            saved_notice.set(false);
        }
    });

    let engine_save = engine;
    let on_save = Callback::new(move |_| {
        let mut next = engine_save.settings.get_untracked();
        next.groq_api_key = draft_groq_key.get_untracked();
        next.groq_model = draft_groq_model.get_untracked();
        next.gemini_api_key = draft_gemini_key.get_untracked();
        next.gemini_model = draft_gemini_model.get_untracked();
        next.openrouter_api_key = draft_openrouter_key.get_untracked();
        next.openrouter_model = draft_openrouter_model.get_untracked();
        next.custom_base_url = draft_custom_url.get_untracked();
        next.custom_api_key = draft_custom_key.get_untracked();
        next.custom_model = draft_custom_model.get_untracked();
        engine_save.update_settings(next);
        saved_notice.set(true);
    });

    view! {
        <Show when=move || settings_open.get()>
            <div class="fixed inset-0 z-50 flex justify-end bg-black/70 backdrop-blur-sm">
                <div
                    class="fixed inset-0"
                    on:click=move |_| settings_open.set(false)
                ></div>

                <aside
                    role="dialog"
                    aria-modal="true"
                    aria-label="Settings and Summary Inspector"
                    class="relative z-10 h-full w-full sm:max-w-md bg-zinc-950 border-l border-zinc-800 flex flex-col shadow-2xl"
                >
                    <div class="safe-top flex items-center justify-between border-b border-zinc-800 px-4 py-3">
                        <div>
                            <h2 class="text-base font-semibold text-white">
                                "Settings & Summary Inspector"
                            </h2>
                            <p class="text-xs text-zinc-400">
                                "BYOK keys stay in browser localStorage only"
                            </p>
                        </div>
                        <button
                            type="button"
                            aria-label="Close drawer"
                            class="min-h-[44px] min-w-[44px] inline-flex items-center justify-center rounded-lg border border-zinc-800 bg-zinc-900 text-zinc-300 hover:bg-zinc-800"
                            on:click=move |_| settings_open.set(false)
                        >
                            "✕"
                        </button>
                    </div>

                    <div class="flex-1 overflow-y-auto p-4 space-y-6">
                        // Live Rolling Summary Inspector
                        <section class="rounded-xl border border-zinc-800 bg-zinc-900/60 p-3.5 space-y-2.5">
                            <div class="flex items-center justify-between">
                                <h3 class="text-xs font-semibold uppercase tracking-wider text-indigo-300">
                                    "Rolling Context Inspector"
                                </h3>
                                <span class="text-[11px] text-zinc-400">
                                    {move || format!("Turns: {}", completed_turns.get())}
                                </span>
                            </div>

                            <div class="grid grid-cols-2 gap-2 text-xs">
                                <div class="rounded-lg bg-zinc-950 border border-zinc-800 p-2">
                                    <div class="text-zinc-500">"Summary Length"</div>
                                    <div class="font-semibold text-zinc-200 mt-0.5">
                                        {move || format!("{}/{MAX_SUMMARY_CHARS} chars", rolling_ctx.get().summary_chars())}
                                    </div>
                                </div>
                                <div class="rounded-lg bg-zinc-950 border border-zinc-800 p-2">
                                    <div class="text-zinc-500">"Recent Window"</div>
                                    <div class="font-semibold text-zinc-200 mt-0.5">
                                        {move || {
                                            let ctx = rolling_ctx.get();
                                            format!(
                                                "{}/4 msgs ({}/{RECENT_WINDOW_MAX_CHARS} ch)",
                                                ctx.recent_window.len(),
                                                ctx.recent_window_chars()
                                            )
                                        }}
                                    </div>
                                </div>
                            </div>

                            <div class="rounded-lg bg-zinc-950 border border-zinc-800 p-2.5 text-xs text-zinc-300 leading-relaxed min-h-[64px] whitespace-pre-wrap">
                                {move || {
                                    let sum = rolling_ctx.get().summary;
                                    if sum.trim().is_empty() {
                                        String::from("No compressed summary yet. Background compression runs every 3 turns or when recent window exceeds 1,500 characters.")
                                    } else {
                                        sum
                                    }
                                }}
                            </div>
                        </section>

                        // BYOK Configuration
                        <section class="space-y-4">
                            <div class="space-y-1">
                                <h3 class="text-xs font-semibold uppercase tracking-wider text-zinc-300">
                                    "Bring Your Own Key (BYOK)"
                                </h3>
                                <p class="text-xs text-zinc-400">
                                    "Sent only over HTTPS via X-Custom-Api-Key. Leave blank to use server-configured free-tier keys."
                                </p>
                            </div>

                            <ProviderConfigFields
                                label="Groq"
                                default_model=ProviderId::Groq.default_model()
                                api_key=draft_groq_key
                                model=draft_groq_model
                            />

                            <ProviderConfigFields
                                label="Google Gemini"
                                default_model=ProviderId::Gemini.default_model()
                                api_key=draft_gemini_key
                                model=draft_gemini_model
                            />

                            <ProviderConfigFields
                                label="OpenRouter"
                                default_model=ProviderId::OpenRouter.default_model()
                                api_key=draft_openrouter_key
                                model=draft_openrouter_model
                            />

                            <div class="rounded-xl border border-zinc-800 bg-zinc-900/40 p-3 space-y-2.5">
                                <div class="text-xs font-semibold text-zinc-200">
                                    "Custom OpenAI-Compatible Endpoint"
                                </div>
                                <div>
                                    <label class="block text-[11px] text-zinc-400 mb-1">
                                        "Base URL"
                                    </label>
                                    <input
                                        type="url"
                                        placeholder="https://api.openai.com/v1"
                                        prop:value=move || draft_custom_url.get()
                                        on:input=move |ev| draft_custom_url.set(event_target_value(&ev))
                                        class="min-h-[44px] w-full rounded-lg border border-zinc-700 bg-zinc-950 px-3 text-xs text-zinc-100 placeholder:text-zinc-600 focus:outline-none focus:ring-2 focus:ring-indigo-500"
                                    />
                                </div>
                                <div>
                                    <label class="block text-[11px] text-zinc-400 mb-1">
                                        "API Key"
                                    </label>
                                    <input
                                        type="password"
                                        placeholder="sk-..."
                                        prop:value=move || draft_custom_key.get()
                                        on:input=move |ev| draft_custom_key.set(event_target_value(&ev))
                                        class="min-h-[44px] w-full rounded-lg border border-zinc-700 bg-zinc-950 px-3 text-xs text-zinc-100 placeholder:text-zinc-600 focus:outline-none focus:ring-2 focus:ring-indigo-500"
                                    />
                                </div>
                                <div>
                                    <label class="block text-[11px] text-zinc-400 mb-1">
                                        "Model Name"
                                    </label>
                                    <input
                                        type="text"
                                        placeholder=ProviderId::Custom.default_model()
                                        prop:value=move || draft_custom_model.get()
                                        on:input=move |ev| draft_custom_model.set(event_target_value(&ev))
                                        class="min-h-[44px] w-full rounded-lg border border-zinc-700 bg-zinc-950 px-3 text-xs text-zinc-100 placeholder:text-zinc-600 focus:outline-none focus:ring-2 focus:ring-indigo-500"
                                    />
                                </div>
                            </div>
                        </section>
                    </div>

                    <div class="safe-bottom border-t border-zinc-800 px-4 py-3 flex items-center justify-between gap-3 bg-zinc-950">
                        <span class="text-xs text-emerald-400">
                            {move || if saved_notice.get() { "Saved to localStorage" } else { "" }}
                        </span>
                        <button
                            type="button"
                            class="min-h-[44px] rounded-xl bg-indigo-600 hover:bg-indigo-500 px-5 text-sm font-semibold text-white transition-colors"
                            on:click=move |_| on_save.run(())
                        >
                            "Save Settings"
                        </button>
                    </div>
                </aside>
            </div>
        </Show>
    }
}

#[component]
fn ProviderConfigFields(
    label: &'static str,
    default_model: &'static str,
    api_key: RwSignal<String>,
    model: RwSignal<String>,
) -> impl IntoView {
    view! {
        <div class="rounded-xl border border-zinc-800 bg-zinc-900/40 p-3 space-y-2.5">
            <div class="text-xs font-semibold text-zinc-200">{label}</div>
            <div>
                <label class="block text-[11px] text-zinc-400 mb-1">"Personal API Key"</label>
                <input
                    type="password"
                    placeholder="Optional personal key"
                    prop:value=move || api_key.get()
                    on:input=move |ev| api_key.set(event_target_value(&ev))
                    class="min-h-[44px] w-full rounded-lg border border-zinc-700 bg-zinc-950 px-3 text-xs text-zinc-100 placeholder:text-zinc-600 focus:outline-none focus:ring-2 focus:ring-indigo-500"
                />
            </div>
            <div>
                <label class="block text-[11px] text-zinc-400 mb-1">"Model Override"</label>
                <input
                    type="text"
                    placeholder=default_model
                    prop:value=move || model.get()
                    on:input=move |ev| model.set(event_target_value(&ev))
                    class="min-h-[44px] w-full rounded-lg border border-zinc-700 bg-zinc-950 px-3 text-xs text-zinc-100 placeholder:text-zinc-600 focus:outline-none focus:ring-2 focus:ring-indigo-500"
                />
            </div>
        </div>
    }
}
