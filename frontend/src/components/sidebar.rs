use crate::state::chat_engine::ChatEngine;
use api_bot_shared::SavedSession;
use leptos::prelude::*;

#[component]
pub fn Sidebar(engine: ChatEngine) -> impl IntoView {
    let sidebar_open = engine.sidebar_open;
    let current_user = engine.current_user;
    let firebase_enabled = engine.firebase_enabled;
    let saved_sessions = engine.saved_sessions;
    let sessions_loading = engine.sessions_loading;
    let session_saving = engine.session_saving;
    let active_session_id = engine.active_session_id;
    let messages = engine.messages;

    let search_query = RwSignal::new(String::new());
    let confirm_delete_id = RwSignal::new(Option::<String>::None);

    let filtered_sessions = Signal::derive(move || {
        let q = search_query.get().trim().to_ascii_lowercase();
        let all = saved_sessions.get();
        if q.is_empty() {
            return all;
        }
        all.into_iter()
            .filter(|s| {
                s.title.to_ascii_lowercase().contains(&q)
                    || s.keywords
                        .iter()
                        .any(|k| k.to_ascii_lowercase().contains(&q))
                    || s.absolute_summary.to_ascii_lowercase().contains(&q)
            })
            .collect::<Vec<SavedSession>>()
    });

    let eng_sign_in = engine.clone();
    let on_sign_in = Callback::new(move |_| eng_sign_in.sign_in_google());

    let eng_save = engine.clone();
    let on_save_session = Callback::new(move |_| eng_save.save_current_session());

    let eng_resume = engine.clone();
    let on_resume = Callback::new(move |sess: SavedSession| {
        eng_resume.resume_session(sess);
        // Close mobile drawer after selection while keeping desktop sidebar usable.
        if let Some(win) = web_sys::window() {
            if let Ok(w) = win.inner_width() {
                if w.as_f64().unwrap_or(1024.0) < 1024.0 {
                    eng_resume.sidebar_open.set(false);
                }
            }
        }
    });

    let eng_delete = engine.clone();
    let on_delete = Callback::new(move |id: String| {
        confirm_delete_id.set(None);
        eng_delete.delete_saved_session(id);
    });

    view! {
        <Show when=move || sidebar_open.get()>
            // Mobile backdrop
            <div
                class="fixed inset-0 z-30 bg-black/60 backdrop-blur-sm lg:hidden"
                on:click=move |_| sidebar_open.set(false)
            ></div>

            <aside
                aria-label="Saved Sessions"
                class="fixed inset-y-0 left-0 z-40 w-[85vw] max-w-xs lg:static lg:z-auto lg:w-80 lg:shrink-0 h-[100dvh] lg:h-auto border-r border-zinc-800/90 bg-zinc-950 flex flex-col shadow-2xl lg:shadow-none"
            >
                <div class="safe-top flex items-center justify-between border-b border-zinc-800/80 px-3.5 py-2.5">
                    <div class="min-w-0">
                        <h2 class="text-sm font-semibold text-zinc-100 truncate">
                            "Saved Sessions"
                        </h2>
                        <p class="text-[11px] text-zinc-400 truncate">
                            "Keyword-indexed Firestore resume"
                        </p>
                    </div>
                    <button
                        type="button"
                        aria-label="Close sessions sidebar"
                        class="min-h-[44px] min-w-[44px] inline-flex items-center justify-center rounded-lg border border-zinc-800 bg-zinc-900 text-zinc-300 hover:bg-zinc-800 lg:hidden"
                        on:click=move |_| sidebar_open.set(false)
                    >
                        "✕"
                    </button>
                </div>

                // Search & Save Controls
                <Show
                    when=move || current_user.get().is_some()
                    fallback=move || {
                        view! {
                            <div class="p-4 m-3 rounded-xl border border-zinc-800 bg-zinc-900/50 space-y-3">
                                <div class="text-xs font-semibold text-zinc-200">
                                    "Guest Mode Active"
                                </div>
                                <p class="text-xs text-zinc-400 leading-relaxed">
                                    "Sign in with Google to save lightweight session summaries and resume any conversation across providers."
                                </p>
                                <Show when=move || firebase_enabled.get()>
                                    <button
                                        type="button"
                                        class="min-h-[44px] w-full rounded-xl bg-indigo-600 hover:bg-indigo-500 px-3 text-xs font-semibold text-white transition-colors"
                                        on:click=move |_| on_sign_in.run(())
                                    >
                                        "Sign in with Google"
                                    </button>
                                </Show>
                            </div>
                        }
                    }
                >
                    <div class="p-3 border-b border-zinc-800/70 space-y-2">
                        <div class="flex items-center gap-2">
                            <input
                                type="search"
                                placeholder="Filter by keyword or title..."
                                aria-label="Filter saved sessions"
                                prop:value=move || search_query.get()
                                on:input=move |ev| search_query.set(event_target_value(&ev))
                                class="min-h-[44px] flex-1 rounded-lg border border-zinc-700 bg-zinc-900 px-3 text-xs text-zinc-100 placeholder:text-zinc-500 focus:outline-none focus:ring-2 focus:ring-indigo-500"
                            />
                        </div>

                        <button
                            type="button"
                            disabled=move || session_saving.get() || messages.get().is_empty()
                            class="min-h-[44px] w-full rounded-xl border border-indigo-500/40 bg-indigo-600/20 hover:bg-indigo-600/30 disabled:opacity-50 px-3 text-xs font-semibold text-indigo-200 transition-colors"
                            on:click=move |_| on_save_session.run(())
                        >
                            {move || {
                                if session_saving.get() {
                                    "Saving Session..."
                                } else {
                                    "Save Current Session"
                                }
                            }}
                        </button>
                    </div>

                    <div class="safe-bottom flex-1 overflow-y-auto p-3 space-y-2.5">
                        <Show when=move || sessions_loading.get()>
                            <div class="text-xs text-zinc-400 text-center py-6">
                                "Loading saved sessions..."
                            </div>
                        </Show>

                        <Show when=move || !sessions_loading.get() && filtered_sessions.get().is_empty()>
                            <div class="text-xs text-zinc-500 text-center py-8 px-3">
                                "No saved sessions match your filter yet."
                            </div>
                        </Show>

                        <For
                            each=move || filtered_sessions.get()
                            key=|s| format!("{}:{}", s.session_id, s.updated_at)
                            children=move |session| {
                                let is_active = active_session_id.get() == session.session_id;
                                let sess_for_card = session.clone();
                                let sess_id_del = session.session_id.clone();
                                let sess_id_check = session.session_id.clone();
                                let sess_id_confirm = session.session_id.clone();
                                let provider_badge = session.last_provider.short_name();
                                let title = session.title.clone();
                                let keywords = session.keywords.clone();

                                view! {
                                    <div class=move || {
                                        if is_active {
                                            "rounded-xl border border-indigo-500/60 bg-indigo-950/25 p-3 space-y-2"
                                        } else {
                                            "rounded-xl border border-zinc-800 bg-zinc-900/60 hover:border-zinc-700 p-3 space-y-2 transition-colors"
                                        }
                                    }>
                                        <div class="flex items-start justify-between gap-2">
                                            <button
                                                type="button"
                                                class="min-h-[44px] flex-1 text-left space-y-1 min-w-0"
                                                on:click=move |_| on_resume.run(sess_for_card.clone())
                                            >
                                                <div class="text-xs font-semibold text-zinc-100 line-clamp-2 break-words">
                                                    {title}
                                                </div>
                                                <div class="flex items-center gap-1.5 text-[10px] text-zinc-400">
                                                    <span class="rounded bg-zinc-800 px-1.5 py-0.5 text-indigo-300 border border-zinc-700/70">
                                                        {provider_badge}
                                                    </span>
                                                </div>
                                            </button>

                                            {move || {
                                                let confirming = confirm_delete_id.get().as_deref() == Some(sess_id_check.as_str());
                                                if confirming {
                                                    let del_id = sess_id_confirm.clone();
                                                    view! {
                                                        <button
                                                            type="button"
                                                            class="min-h-[44px] px-2 rounded-lg bg-rose-600 hover:bg-rose-500 text-[11px] font-semibold text-white shrink-0"
                                                            on:click=move |_| on_delete.run(del_id.clone())
                                                        >
                                                            "Confirm?"
                                                        </button>
                                                    }.into_any()
                                                } else {
                                                    let arm_id = sess_id_del.clone();
                                                    view! {
                                                        <button
                                                            type="button"
                                                            title="Delete session"
                                                            aria-label="Delete session"
                                                            class="min-h-[44px] min-w-[44px] inline-flex items-center justify-center rounded-lg text-zinc-400 hover:text-rose-300 hover:bg-rose-950/40 shrink-0"
                                                            on:click=move |_| confirm_delete_id.set(Some(arm_id.clone()))
                                                        >
                                                            "🗑"
                                                        </button>
                                                    }.into_any()
                                                }
                                            }}
                                        </div>

                                        {(!keywords.is_empty()).then(|| {
                                            view! {
                                                <div class="flex flex-wrap gap-1.5">
                                                    {keywords
                                                        .iter()
                                                        .cloned()
                                                        .map(|kw| {
                                                            let sess_kw = session.clone();
                                                            view! {
                                                                <button
                                                                    type="button"
                                                                    class="min-h-[28px] rounded-full border border-zinc-700/80 bg-zinc-800/80 hover:border-indigo-500/60 hover:text-indigo-200 px-2.5 py-0.5 text-[11px] text-zinc-300 transition-colors"
                                                                    on:click=move |_| on_resume.run(sess_kw.clone())
                                                                >
                                                                    {kw}
                                                                </button>
                                                            }
                                                        })
                                                        .collect_view()}
                                                </div>
                                            }
                                        })}
                                    </div>
                                }
                            }
                        />
                    </div>
                </Show>
            </aside>
        </Show>
    }
}
