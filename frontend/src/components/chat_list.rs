use crate::state::chat_engine::{copy_text_to_clipboard, ChatEngine, Message};
use crate::utils::sanitizer::render_safe_markdown;
use api_bot_shared::Role;
use gloo_timers::callback::Timeout;
use leptos::prelude::*;
use wasm_bindgen::JsCast;

#[component]
pub fn ChatList(engine: ChatEngine) -> impl IntoView {
    let messages = engine.messages;
    let error_banner = engine.error_banner;
    let resumed_banner = engine.resumed_context_banner;
    let scroll_ref = NodeRef::<leptos::html::Main>::new();

    Effect::new(move |_| {
        let _ = messages.get();
        let _ = error_banner.get();
        if let Some(el) = scroll_ref.get() {
            let html_el: &web_sys::Element = el.as_ref();
            html_el.set_scroll_top(html_el.scroll_height());
        }
    });

    // Event delegation for code-block Copy buttons injected inside sanitized markdown HTML.
    let on_container_click = move |ev: web_sys::MouseEvent| {
        let Some(target) = ev.target() else {
            return;
        };
        let Ok(el) = target.dyn_into::<web_sys::Element>() else {
            return;
        };
        let Ok(Some(btn)) = el.closest(".code-copy-btn") else {
            return;
        };
        let Ok(Some(wrapper)) = btn.closest(".code-block-wrapper") else {
            return;
        };
        let Ok(Some(code_el)) = wrapper.query_selector("pre code") else {
            return;
        };
        let code_text = code_el.text_content().unwrap_or_default();
        copy_text_to_clipboard(&code_text);

        btn.set_text_content(Some("Copied!"));
        let btn_clone = btn.clone();
        Timeout::new(1_500, move || {
            btn_clone.set_text_content(Some("Copy"));
        })
        .forget();
    };

    let engine_retry = engine.clone();
    let engine_switch = engine.clone();
    let engine_dismiss = engine.clone();
    let on_retry = Callback::new(move |_| engine_retry.retry_last());
    let on_switch = Callback::new(move |_| engine_switch.switch_and_retry());
    let on_dismiss = Callback::new(move |_| engine_dismiss.dismiss_error());
    let engine_dismiss_resumed = engine.clone();
    let on_dismiss_resumed = Callback::new(move |_| engine_dismiss_resumed.dismiss_resumed_banner());
    let engine_welcome = engine.clone();
    let engine_settings = engine;

    view! {
        <main
            node_ref=scroll_ref
            on:click=on_container_click
            class="flex-1 overflow-y-auto px-3 sm:px-6 py-4 sm:py-6 scroll-smooth"
        >
            <div class="max-w-3xl mx-auto w-full flex flex-col gap-4">
                // Dismissible Resumed Context Banner
                <Show when=move || resumed_banner.get().is_some()>
                    {move || {
                        let Some((keywords, summary)) = resumed_banner.get() else {
                            return view! { <div></div> }.into_any();
                        };
                        let snippet: String = summary.chars().take(180).collect();
                        let suffix = if summary.chars().count() > 180 { "…" } else { "" };
                        view! {
                            <div class="rounded-xl border border-indigo-500/40 bg-indigo-950/30 p-3.5 text-xs sm:text-sm text-indigo-100">
                                <div class="flex items-start justify-between gap-2">
                                    <div class="space-y-1.5 min-w-0">
                                        <div class="font-semibold text-indigo-200 flex items-center gap-2 flex-wrap">
                                            <span>"Resumed Session Context"</span>
                                            {keywords
                                                .into_iter()
                                                .map(|kw| {
                                                    view! {
                                                        <span class="rounded-full bg-indigo-500/20 border border-indigo-500/30 px-2 py-0.5 text-[11px] font-medium text-indigo-200">
                                                            {kw}
                                                        </span>
                                                    }
                                                })
                                                .collect_view()}
                                        </div>
                                        <p class="text-xs text-indigo-200/80 leading-relaxed break-words">
                                            {format!("{snippet}{suffix}")}
                                        </p>
                                    </div>
                                    <button
                                        type="button"
                                        aria-label="Dismiss resumed context banner"
                                        class="min-h-[44px] min-w-[44px] inline-flex items-center justify-center rounded-lg text-indigo-300 hover:bg-indigo-900/40 shrink-0"
                                        on:click=move |_| on_dismiss_resumed.run(())
                                    >
                                        "✕"
                                    </button>
                                </div>
                            </div>
                        }.into_any()
                    }}
                </Show>

                <Show when=move || messages.get().is_empty()>
                    <WelcomePanel
                        engine=engine_welcome.clone()
                        on_open_settings=Callback::new(move |_| engine_settings.settings_open.set(true))
                    />
                </Show>

                <For
                    each=move || messages.get()
                    key=|msg| format!("{}:{}:{}", msg.id, msg.content.len(), msg.is_streaming)
                    children=move |msg| view! { <MessageBubble message=msg /> }
                />

                // Actionable Error Banner with one-click Retry & Switch Provider Now
                <Show when=move || error_banner.get().is_some()>
                    {move || {
                        let Some(err) = error_banner.get() else {
                            return view! { <div></div> }.into_any();
                        };
                        let status = err.status_code();
                        let msg = err.user_message();
                        view! {
                            <div
                                role="alert"
                                class="rounded-xl border border-rose-500/40 bg-rose-950/40 p-3.5 sm:p-4 text-sm text-rose-100 shadow-lg"
                            >
                                <div class="flex items-start justify-between gap-3">
                                    <div class="space-y-1 min-w-0">
                                        <div class="flex items-center gap-2 flex-wrap">
                                            <span class="inline-flex items-center rounded bg-rose-500/20 px-2 py-0.5 text-xs font-semibold text-rose-200 border border-rose-500/30">
                                                {format!("HTTP {status}")}
                                            </span>
                                            <span class="font-semibold text-rose-100">
                                                "Request Failed"
                                            </span>
                                        </div>
                                        <p class="text-rose-200/90 text-xs sm:text-sm break-words">
                                            {msg}
                                        </p>
                                    </div>
                                    <button
                                        type="button"
                                        aria-label="Dismiss error"
                                        class="min-h-[44px] min-w-[44px] inline-flex items-center justify-center rounded-lg text-rose-300 hover:bg-rose-900/50 shrink-0"
                                        on:click=move |_| on_dismiss.run(())
                                    >
                                        "✕"
                                    </button>
                                </div>
                                <div class="mt-3 flex flex-wrap items-center gap-2">
                                    <button
                                        type="button"
                                        class="min-h-[44px] inline-flex items-center justify-center rounded-lg bg-rose-600 hover:bg-rose-500 px-3.5 text-xs sm:text-sm font-medium text-white transition-colors"
                                        on:click=move |_| on_retry.run(())
                                    >
                                        "Retry"
                                    </button>
                                    <button
                                        type="button"
                                        class="min-h-[44px] inline-flex items-center justify-center rounded-lg border border-amber-500/40 bg-amber-500/15 hover:bg-amber-500/25 px-3.5 text-xs sm:text-sm font-medium text-amber-200 transition-colors"
                                        on:click=move |_| on_switch.run(())
                                    >
                                        "Switch Provider Now"
                                    </button>
                                </div>
                            </div>
                        }.into_any()
                    }}
                </Show>
            </div>
        </main>
    }
}

#[component]
fn MessageBubble(message: Message) -> impl IntoView {
    let copied = RwSignal::new(false);

    if message.role == Role::User {
        return view! {
            <div class="flex justify-end">
                <div class="max-w-[90%] sm:max-w-[80%] rounded-2xl rounded-br-sm bg-indigo-600 px-4 py-3 text-sm sm:text-[15px] text-white shadow-sm whitespace-pre-wrap break-words">
                    {message.content}
                </div>
            </div>
        }
        .into_any();
    }

    let provider_label = message
        .provider
        .map(|p| p.display_name())
        .unwrap_or("Assistant");
    let latency_text = message.latency_ms.map(|ms| format!("{ms} ms"));
    let raw_for_copy = message.content.clone();
    let html_content = if message.content.is_empty() && message.is_streaming {
        String::from("<p class=\"text-zinc-400 italic\">Thinking…</p>")
    } else {
        render_safe_markdown(&message.content)
    };

    view! {
        <article class="rounded-2xl border border-zinc-800/90 bg-zinc-900/70 p-3.5 sm:p-5 shadow-sm">
            <div class="flex items-center justify-between gap-2 mb-2.5 pb-2 border-b border-zinc-800/70">
                <div class="flex items-center gap-2 flex-wrap">
                    <span class="inline-flex items-center rounded-md bg-zinc-800 px-2 py-0.5 text-xs font-medium text-indigo-300 border border-zinc-700/80">
                        {provider_label}
                    </span>
                    {latency_text.map(|lat| {
                        view! {
                            <span class="text-[11px] text-zinc-400">{lat}</span>
                        }
                    })}
                    {message.is_streaming.then(|| {
                        view! {
                            <span class="inline-flex items-center gap-1 text-[11px] text-emerald-400">
                                <span class="w-1.5 h-1.5 rounded-full bg-emerald-400 animate-pulse"></span>
                                "Live"
                            </span>
                        }
                    })}
                </div>

                <button
                    type="button"
                    aria-label="Copy response"
                    class="min-h-[44px] min-w-[44px] sm:min-h-[36px] inline-flex items-center justify-center rounded-lg border border-zinc-700/80 bg-zinc-800/80 hover:bg-zinc-700 px-2.5 text-xs font-medium text-zinc-200 transition-colors"
                    on:click=move |_| {
                        copy_text_to_clipboard(&raw_for_copy);
                        copied.set(true);
                        Timeout::new(1_500, move || copied.set(false)).forget();
                    }
                >
                    {move || if copied.get() { "Copied!" } else { "Copy" }}
                </button>
            </div>

            <div
                class="markdown-body text-sm sm:text-[15px] text-zinc-100"
                inner_html=html_content
            ></div>
        </article>
    }
    .into_any()
}

#[component]
fn WelcomePanel(engine: ChatEngine, on_open_settings: Callback<()>) -> impl IntoView {
    let starters = [
        "Explain Rust ownership vs borrowing with a concise example.",
        "Write an async reqwest SSE client in Rust without unwrap().",
        "Compare Groq, Gemini, and OpenRouter free-tier limits.",
    ];

    view! {
        <section class="my-4 sm:my-10 rounded-2xl border border-zinc-800 bg-zinc-900/50 p-5 sm:p-8 text-center space-y-5">
            <div class="space-y-2">
                <h2 class="text-xl sm:text-2xl font-bold tracking-tight text-white">
                    "API BOT"
                </h2>
                <p class="text-xs sm:text-sm text-zinc-400 max-w-xl mx-auto leading-relaxed">
                    "Fault-tolerant multi-provider Rust + WebAssembly AI chat. Switches automatically on 429, 402, 503, or > 8s timeout while isolating payloads with an 800-char rolling summary and 2-turn window."
                </p>
            </div>

            <div class="grid grid-cols-1 sm:grid-cols-3 gap-2.5 text-left">
                {starters
                    .into_iter()
                    .map(|prompt| {
                        let eng = engine.clone();
                        view! {
                            <button
                                type="button"
                                class="min-h-[44px] rounded-xl border border-zinc-800 bg-zinc-950/70 hover:border-indigo-500/50 hover:bg-zinc-900 p-3 text-xs sm:text-sm text-zinc-300 transition-colors text-left"
                                on:click=move |_| eng.send_message(prompt.to_string())
                            >
                                {prompt}
                            </button>
                        }
                    })
                    .collect_view()}
            </div>

            <div class="pt-1">
                <button
                    type="button"
                    class="min-h-[44px] inline-flex items-center justify-center rounded-xl border border-zinc-700 bg-zinc-800/80 hover:bg-zinc-700 px-4 text-xs sm:text-sm font-medium text-zinc-100 transition-colors"
                    on:click=move |_| on_open_settings.run(())
                >
                    "Configure BYOK Keys & Inspect Context"
                </button>
            </div>
        </section>
    }
}
