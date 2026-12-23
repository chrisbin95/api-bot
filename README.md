# API BOT (`api-bot`)

Fault-tolerant, zero-cost multi-provider AI chatbot written in **Rust** (**Leptos CSR -> WebAssembly** frontend + **Vercel Serverless Rust** backend) with strict rolling-context payload isolation and quota-aware automatic provider failover.

---

## Architecture Overview

- **Frontend (`frontend/`, compiled to `wasm32-unknown-unknown` via Trunk):**
  - Reactive UI built with **Leptos 0.8 (CSR)** and responsive mobile-first Tailwind CSS (`100dvh`, `env(safe-area-inset-bottom)`, `44px` minimum touch targets, `overflow-x-auto` code blocks).
  - Deterministic state machine (`frontend/src/state/chat_engine.rs`) maintaining `RollingContext`:
    - `summary`: compressed factual state capped at **800 characters**.
    - `recent_window`: capped at the **last 2 message turns** (up to 4 messages).
    - Full conversation history is **never** transmitted to any LLM API.
  - Strict Markdown-to-HTML sanitization (`frontend/src/utils/sanitizer.rs`) using `pulldown-cmark` + `ammonia` (strips `<script>`, `<iframe>`, `<object>`, `on*` handlers, and `javascript:` URIs).
  - Real-time SSE cancellation via browser `AbortController` (`Stop` button or provider switch).
- **Shared (`shared/`):**
  - Shared `ProviderId`, `AppError` (mapped to HTTP `429`, `401`, `504`, `502`, `422`, `413`), `ChatRequest`, `SummarizeRequest`, `SummarizeResponse`, and `StreamEvent`.
- **Serverless Backend (`api/`):**
  - `api/chat.rs`: Unified SSE normalizer for **Groq**, **Google Gemini**, **OpenRouter**, and **Custom OpenAI-Compatible** endpoints, enforcing an `8s` initial-byte timeout and `4,000`-char prompt cap.
  - `api/summarize.rs`: Fault-tolerant rolling context compressor with automatic secondary provider fallback.

---

## Supported Free-Tier Providers & API Key Setup

You can configure server-side fallback keys via environment variables **or** enter personal keys ("BYOK") in the **Settings & Summary Inspector** drawer (stored only in browser `localStorage` and forwarded via `X-Custom-Api-Key` headers).

| Provider | Default Model | Environment Variable | Free Key Source |
| :--- | :--- | :--- | :--- |
| **Groq** | `llama-3.3-70b-versatile` | `GROQ_API_KEY` | [console.groq.com](https://console.groq.com) |
| **Google Gemini** | `gemini-2.5-flash` | `GEMINI_API_KEY` | [aistudio.google.com](https://aistudio.google.com) |
| **OpenRouter** | `openrouter/free` | `OPENROUTER_API_KEY` | [openrouter.ai](https://openrouter.ai) |
| **Custom OpenAI-Compatible** | `gpt-4o-mini` (configurable) | N/A (BYOK in Settings) | Any OpenAI-compatible URL + key |

### Automatic Failover Triggers
The chat engine automatically freezes input, displays `"Switching to [Provider B] & transferring context..."`, injects `RollingContext.summary` into Provider B's system prompt, drops Provider A's raw history, and retries ONLY the pending message when the active provider returns:
- `HTTP 429` (Rate Limit / Quota Exceeded)
- `HTTP 402` (Payment / Quota Required)
- `HTTP 503` (Service Unavailable)
- Initial-byte latency `> 8s` (`HTTP 504 UpstreamTimeout`)

---

## Local Development

### Prerequisites
- Rust toolchain (`rustup target add wasm32-unknown-unknown`)
- Trunk (`cargo install trunk --locked`)
- Optional for full-stack local Vercel dev: [Vercel CLI](https://vercel.com/docs/cli) (`npm i -g vercel`)

### 1. Build & Lint Verification
```bash
# Strict clippy check (forbids unwrap/expect/panic)
cargo clippy --all-targets -- -D warnings

# Build Wasm frontend into ./dist
trunk build --release

# Verify serverless Rust binaries compile cleanly
cargo check --bin chat --bin summarize
```

### 2. Run Locally
Set your free-tier environment variables in a local `.env` file (never commit `.env`):
```env
GROQ_API_KEY=gsk_...
GEMINI_API_KEY=AIza...
OPENROUTER_API_KEY=sk-or-...
```

Then run with Vercel CLI (serves both `/dist` and `/api/*.rs` endpoints):
```bash
trunk build --release
vercel dev
```

Or run the frontend dev server alone (for UI iteration):
```bash
trunk serve
```

---

## One-Click Vercel Deployment

1. Push this repository to GitHub/GitLab/Bitbucket (or click **Deploy with Vercel** below after pushing):

   [![Deploy with Vercel](https://vercel.com/button)](https://vercel.com/new)

2. In Vercel Project Settings:
   - **Framework Preset:** `Other`
   - **Build & Output Settings:** Automatically configured by `vercel.json` (`trunk build --release` -> `dist/`).
   - **Environment Variables:** Add `GROQ_API_KEY`, `GEMINI_API_KEY`, and/or `OPENROUTER_API_KEY` (optional if users supply BYOK keys in Settings).
3. Deploy! Vercel compiles `api/chat.rs` and `api/summarize.rs` via `vercel_runtime` and serves the Trunk Wasm bundle from `dist/`.

---

## Firebase Authentication & Firestore Setup (Optional — Guest Mode Works Without Config)

If `firebase-config.js` is absent, **API BOT** runs in **Guest Mode** with zero errors. To enable **Sign in with Google** and **Keyword-Based Session Resume** across devices:

1. **Create a Firebase Project:**
   - Go to the [Firebase Console](https://console.firebase.google.com/) and create a project (or select an existing one).
2. **Enable Google Authentication:**
   - Open **Build -> Authentication -> Sign-in method**.
   - Enable the **Google** provider and add your local (`localhost`) and Vercel (`*.vercel.app`) domains under **Settings -> Authorized domains**.
3. **Create a Cloud Firestore Database:**
   - Open **Build -> Firestore Database -> Create database** (Production mode).
4. **Deploy Security Rules (`firestore.rules`):**
   - Install the Firebase CLI (`npm i -g firebase-tools`), log in (`firebase login`), and deploy the included [firestore.rules](firestore.rules):
     ```bash
     firebase deploy --only firestore:rules
     ```
   - These rules restrict all reads/writes under `users/{uid}/sessions/{sessionId}` strictly to the owning authenticated user (`request.auth.uid == userId`) and enforce `absolute_summary.size() <= 1500`.
5. **Configure `firebase-config.js`:**
   - Copy [firebase-config.example.js](firebase-config.example.js) to `firebase-config.js` and fill in your Firebase Web App credentials (`apiKey`, `authDomain`, `projectId`, `storageBucket`, `messagingSenderId`, `appId`).
   - Place `firebase-config.js` in `dist/` (or serve it at `/firebase-config.js` on Vercel).
   - Note: `api-bot` uses `RollingContext` (`<= 1,000`-char `summary`) and `SavedSession` (`<= 4` recent turns), keeping Firestore storage minimal and free-tier friendly.
