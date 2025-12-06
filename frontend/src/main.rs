use gloo_net::http::Request;
use serde::Deserialize;
use web_sys::{Event, FormData, HtmlInputElement, HtmlTextAreaElement, File};
use web_sys::wasm_bindgen::JsCast;
use yew::prelude::*;

// ------------ Types for parsed JSON from /api/query ------------

#[derive(Clone, Debug, Deserialize)]
struct MatchInfo {
    id: String,
    score: f32,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    text: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct QueryResponse {
    #[serde(default)]
    question: Option<String>,
    #[serde(default)]
    answer: Option<String>,
    #[serde(rename = "vectorMatches", default)]
    vector_matches: Vec<MatchInfo>,
}

// Helper to shorten long IDs for display
fn shorten_id(id: &str) -> String {
    if id.len() <= 12 {
        id.to_string()
    } else {
        format!("{}…{}", &id[..6], &id[id.len() - 4..])
    }
}

#[function_component(App)]
pub fn app() -> Html {
    let selected_files = use_state(|| Vec::<File>::new());
    let question = use_state(|| "".to_string());

    let upload_status = use_state(|| "".to_string()); // raw JSON / text from /api/upload
    let query_raw = use_state(|| "".to_string());     // raw JSON from /api/query

    let query_answer = use_state(|| "".to_string());  // parsed answer text
    let query_matches = use_state(|| Vec::<MatchInfo>::new());
    let matches_open = use_state(|| false);

    let selected_match = use_state(|| None::<MatchInfo>);

    let loading = use_state(|| false);

    // -----------------------------
    // MULTI-FILE SELECT
    // -----------------------------
    let on_file_change = {
        let selected_files = selected_files.clone();
        Callback::from(move |e: Event| {
            let input: HtmlInputElement = e
                .target()
                .unwrap()
                .dyn_into()
                .unwrap();

            let mut vec = Vec::new();

            if let Some(list) = input.files() {
                for i in 0..list.length() {
                    if let Some(file) = list.get(i) {
                        vec.push(file);
                    }
                }
            }

            selected_files.set(vec);
        })
    };

    // -----------------------------
    // QUESTION INPUT (now textarea)
    // -----------------------------
    let on_question_input = {
        let question = question.clone();
        Callback::from(move |e: InputEvent| {
            let textarea: HtmlTextAreaElement = e.target_unchecked_into::<HtmlTextAreaElement>();
            let v = textarea.value();
            question.set(v);
        })
    };

    // -----------------------------
    // UPLOAD BUTTON → /api/upload
    // -----------------------------
    let on_upload = {
        let selected_files = selected_files.clone();
        let upload_status = upload_status.clone();
        let loading = loading.clone();

        Callback::from(move |_| {
            let files_cl = (*selected_files).clone();
            let upload_status_cl = upload_status.clone();
            let loading_cl = loading.clone();

            if files_cl.is_empty() {
                upload_status_cl.set("Please select at least one file to upload.".to_string());
                return;
            }

            loading_cl.set(true);
            upload_status_cl.set("".to_string());

            wasm_bindgen_futures::spawn_local(async move {
                let form = FormData::new().unwrap();

                for f in files_cl {
                    form.append_with_blob_and_filename("file", &f, &f.name())
                        .unwrap();
                }

                let result = Request::post("https://docqa-worker.mikegyver.workers.dev/api/upload")
                    .body(form)
                    .expect("valid request")
                    .send()
                    .await;

                loading_cl.set(false);

                match result {
                    Ok(resp) => match resp.text().await {
                        Ok(txt) => upload_status_cl.set(txt),
                        Err(_) => upload_status_cl.set("Error reading upload response text.".into()),
                    },
                    Err(_) => upload_status_cl.set("Network error during upload.".into()),
                }
            });
        })
    };

    // -----------------------------
    // QUERY BUTTON → /api/query
    // -----------------------------
    let on_query = {
        let question = question.clone();
        let query_raw = query_raw.clone();
        let query_answer = query_answer.clone();
        let query_matches = query_matches.clone();
        let matches_open = matches_open.clone();
        let selected_match = selected_match.clone();
        let loading = loading.clone();

        Callback::from(move |_| {
            let q_cl = (*question).clone();
            let query_raw_cl = query_raw.clone();
            let query_answer_cl = query_answer.clone();
            let query_matches_cl = query_matches.clone();
            let matches_open_cl = matches_open.clone();
            let selected_match_cl = selected_match.clone();
            let loading_cl = loading.clone();

            if q_cl.trim().is_empty() {
                query_answer_cl.set("Please enter a question to query the KB.".to_string());
                query_matches_cl.set(Vec::new());
                query_raw_cl.set("".to_string());
                selected_match_cl.set(None);
                return;
            }

            loading_cl.set(true);
            query_answer_cl.set("".to_string());
            query_matches_cl.set(Vec::new());
            query_raw_cl.set("".to_string());
            selected_match_cl.set(None);

            wasm_bindgen_futures::spawn_local(async move {
                let form = FormData::new().unwrap();
                form.append_with_str("question", &q_cl).unwrap();

                let result = Request::post("https://docqa-worker.mikegyver.workers.dev/api/query")
                    .body(form)
                    .expect("valid request")
                    .send()
                    .await;

                loading_cl.set(false);

                match result {
                    Ok(resp) => match resp.text().await {
                        Ok(txt) => {
                            // Always keep raw JSON for debugging
                            query_raw_cl.set(txt.clone());

                            // Try to parse into QueryResponse
                            match serde_json::from_str::<QueryResponse>(&txt) {
                                Ok(data) => {
                                    let q_label = data
                                        .question
                                        .unwrap_or_else(|| "(question not returned)".to_string());
                                    let ans = data
                                        .answer
                                        .unwrap_or_else(|| "No 'answer' field in response.".to_string());

                                    // Use both in the answer panel
                                    let combined = format!("Q: {}\n\n{}", q_label, ans);
                                    query_answer_cl.set(combined);

                                    query_matches_cl.set(data.vector_matches);
                                    matches_open_cl.set(true);
                                    selected_match_cl.set(None);
                                }
                                Err(_) => {
                                    query_answer_cl.set(
                                        "Could not parse JSON response from worker.".to_string(),
                                    );
                                    query_matches_cl.set(Vec::new());
                                    selected_match_cl.set(None);
                                }
                            }
                        }
                        Err(_) => {
                            query_answer_cl.set("Error reading query response text.".into());
                            query_matches_cl.set(Vec::new());
                            selected_match_cl.set(None);
                        }
                    },
                    Err(_) => {
                        query_answer_cl.set("Network error during query.".into());
                        query_matches_cl.set(Vec::new());
                        selected_match_cl.set(None);
                    }
                }
            });
        })
    };

    // -----------------------------
    // TOGGLE MATCHES VISIBILITY
    // -----------------------------
    let on_toggle_matches = {
        let matches_open = matches_open.clone();
        Callback::from(move |_| {
            matches_open.set(!*matches_open);
        })
    };

    // -----------------------------
    // UI
    // -----------------------------
    html! {
        <div
            style="
                min-height: 100vh;
                margin: 0;
                padding: 24px;
                box-sizing: border-box;
                background: radial-gradient(circle at top left, #1b2a4a 0, #050816 40%, #02040b 100%);
                color: #e5ecff;
                display: flex;
                justify-content: center;
                align-items: flex-start;
                font-family: system-ui, -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif;
            "
        >
            <div
                style="
                    width: 100%;
                    max-width: 1200px;
                    background: rgba(10, 14, 35, 0.92);
                    border-radius: 18px;
                    box-shadow:
                        0 18px 40px rgba(0, 0, 0, 0.55),
                        0 0 0 1px rgba(120, 150, 255, 0.25);
                    padding: 24px 28px 18px 28px;
                    backdrop-filter: blur(18px);
                    border: 1px solid rgba(130, 168, 255, 0.35);
                "
            >
                
                <div style="display: flex; justify-content: space-between; align-items: center; gap: 16px; margin-bottom: 12px;">
                    <div>
                        <div style="display: inline-flex; align-items: center; gap: 8px; padding: 4px 10px; border-radius: 999px; background: linear-gradient(90deg, #00f5a0, #00d9f5); font-size: 11px; letter-spacing: 0.08em; text-transform: uppercase; color: #021016;">
                            <span>{ "Live DocQA" }</span>
                            <span style="font-size: 16px;">{ "🧠" }</span>
                        </div>
                        <h1 style="margin: 8px 0 4px 0; font-size: 24px; font-weight: 650; letter-spacing: 0.02em;">
                            { "Rust + Yew + Cloudflare RAG Console" }
                        </h1>
                        <p style="margin: 0; font-size: 13px; color: #a9b4d9;">
                            { "Upload TXT / DOCX, let Cloudflare Workers + Vectorize + OpenAI answer questions over your mini-knowledge base." }
                        </p>
                    </div>

                    <div style="text-align: right; font-size: 11px; color: #8fa0e5;">
                        <div style="margin-bottom: 4px;">
                            { "Powered by OpenAI (can also answer general questions like 5!)" }
                        </div>
                        <div style="display: inline-flex; flex-wrap: wrap; gap: 4px; justify-content: flex-end;">
                            <span style="padding: 3px 8px; border-radius: 999px; background: rgba(64, 196, 255, 0.1); border: 1px solid rgba(64, 196, 255, 0.35);">
                                { "🦀 Rust" }
                            </span>
                            <span style="padding: 3px 8px; border-radius: 999px; background: rgba(129, 140, 248, 0.16); border: 1px solid rgba(129, 140, 248, 0.5);">
                                { "🌿 Yew" }
                            </span>
                            <span style="padding: 3px 8px; border-radius: 999px; background: rgba(45, 212, 191, 0.1); border: 1px solid rgba(45, 212, 191, 0.5);">
                                { "☁️ Cloudflare Workers + Vectorize" }
                            </span>
                            <span style="padding: 3px 8px; border-radius: 999px; background: rgba(250, 250, 250, 0.06); border: 1px solid rgba(250, 250, 250, 0.25);">
                                { "🤖 OpenAI" }
                            </span>
                        </div>
                    </div>
                </div>

                
                <div style="display: grid; grid-template-columns: minmax(0, 1.5fr) minmax(0, 1.2fr); gap: 18px; margin-top: 12px;">
                    
                    <div style="display: flex; flex-direction: column; gap: 16px;">

                        
                        <div
                            style="
                                background: radial-gradient(circle at top left, rgba(129, 140, 248, 0.16), rgba(15, 23, 42, 0.97));
                                border-radius: 14px;
                                padding: 14px 16px 12px 16px;
                                border: 1px solid rgba(148, 163, 253, 0.45);
                                box-shadow: 0 10px 24px rgba(15, 23, 42, 0.9);
                            "
                        >
                            <div style="display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-bottom: 8px;">
                                <div>
                                    <h3 style="margin: 0 0 2px 0; font-size: 15px; font-weight: 600;">
                                        { "1. Upload documents to the Knowledge Base" }
                                    </h3>
                                    <p style="margin: 0; font-size: 12px; color: #c7d2fe;">
                                        { "Drop in TXT / DOCX files. They’ll be chunked, embedded, and sent to your docqa_index Vectorize store." }
                                    </p>
                                </div>
                                <span style="font-size: 18px;">{ "📥" }</span>
                            </div>

                            <div
                                style="
                                    margin-top: 8px;
                                    padding: 10px;
                                    border-radius: 10px;
                                    border: 1px dashed rgba(191, 219, 254, 0.6);
                                    background: rgba(15, 23, 42, 0.9);
                                "
                            >
                                <label style="font-size: 12px; color: #dbeafe; display: block; margin-bottom: 6px;">
                                    { "Select one or more TXT / DOCX files:" }
                                </label>

                                <input
                                    type="file"
                                    multiple=true
                                    onchange={on_file_change}
                                    style="
                                        width: 100%;
                                        font-size: 12px;
                                        color: #e5ecff;
                                        background: transparent;
                                    "
                                />

                                <ul style="margin: 6px 0 0 0; padding-left: 16px; font-size: 12px; color: #cbd5f5; max-height: 80px; overflow: auto;">
                                    { for selected_files.iter().map(|f| html! { <li>{ f.name() }</li> }) }
                                </ul>
                            </div>

                            <button
                                onclick={on_upload}
                                style="
                                    margin-top: 10px;
                                    padding: 7px 14px;
                                    font-size: 12px;
                                    font-weight: 500;
                                    border-radius: 999px;
                                    border: none;
                                    cursor: pointer;
                                    background: linear-gradient(90deg, #4f46e5, #7c3aed);
                                    color: #f9fafb;
                                    box-shadow: 0 8px 18px rgba(79, 70, 229, 0.5);
                                "
                            >
                                { "Upload & Index" }
                            </button>

                            <details style="margin-top: 10px;">
                                <summary style="font-size: 11px; color: #c7d2fe; cursor: pointer;">
                                    { "Show upload debug (raw JSON)" }
                                </summary>
                                <pre
                                    style="
                                        margin-top: 6px;
                                        white-space: pre-wrap;
                                        background: rgba(15, 23, 42, 0.9);
                                        padding: 8px;
                                        border-radius: 8px;
                                        border: 1px solid rgba(148, 163, 253, 0.3);
                                        max-height: 140px;
                                        overflow: auto;
                                        font-size: 11px;
                                    "
                                >
                                    { (*upload_status).clone() }
                                </pre>
                            </details>
                        </div>

                        
                        <div
                            style="
                                background: radial-gradient(circle at top right, rgba(45, 212, 191, 0.12), rgba(15, 23, 42, 0.98));
                                border-radius: 14px;
                                padding: 14px 16px 12px 16px;
                                border: 1px solid rgba(56, 189, 248, 0.4);
                                box-shadow: 0 10px 26px rgba(8, 47, 73, 0.8);
                            "
                        >
                            <div style="display: flex; justify-content: space-between; align-items: center; gap: 8px; margin-bottom: 8px;">
                                <div>
                                    <h3 style="margin: 0 0 2px 0; font-size: 15px; font-weight: 600;">
                                        { "2. Ask questions against your Knowledge Base" }
                                    </h3>
                                    <p style="margin: 0; font-size: 12px; color: #a5f3fc;">
                                        { "Answers use both your documents and OpenAI’s model. It will still answer general questions (e.g., 'What is 5!?')." }
                                    </p>
                                </div>
                                <span style="font-size: 18px;">{ "🤖" }</span>
                            </div>

                            <textarea
                                placeholder="Ask a question about your uploaded documents (or anything)..."
                                value={(*question).clone()}
                                oninput={on_question_input}
                                rows={4}
                                style="
                                    width: 100%;
                                    padding: 8px 10px;
                                    margin-top: 4px;
                                    border-radius: 12px;
                                    border: 1px solid rgba(125, 211, 252, 0.6);
                                    background: rgba(15, 23, 42, 0.92);
                                    color: #e0f2fe;
                                    font-size: 12px;
                                    outline: none;
                                    resize: vertical;
                                    min-height: 72px;
                                    max-height: 180px;
                                "
                            >
                            </textarea>

                            <div style="display: flex; align-items: center; gap: 10px; margin-top: 8px;">
                                <button
                                    onclick={on_query}
                                    style="
                                        padding: 7px 14px;
                                        font-size: 12px;
                                        font-weight: 500;
                                        border-radius: 999px;
                                        border: none;
                                        cursor: pointer;
                                        background: linear-gradient(90deg, #0ea5e9, #22c55e);
                                        color: #f9fafb;
                                        box-shadow: 0 8px 18px rgba(14, 165, 233, 0.55);
                                    "
                                >
                                    { "Ask the KB" }
                                </button>

                                {
                                    if *loading {
                                        html! { <span style="font-size: 12px; color: #bae6fd;">{ "⏳ Processing..." }</span> }
                                    } else {
                                        html! { <span style="font-size: 11px; color: #94a3b8;">{ "Tip: Multiline questions welcome — try “Summarize, then compare, then rate importance”. " }</span> }
                                    }
                                }
                            </div>

                            
                            <div style="display: flex; gap: 10px; align-items: flex-start; margin-top: 10px;">

                                
                                <div style="flex: 1.4; min-width: 0;">
                                    <h4 style="margin: 0 0 4px 0; font-size: 13px; color: #e0f2fe;">
                                        { "Answer" }
                                    </h4>
                                    <div
                                        style="
                                            background: rgba(15, 118, 110, 0.18);
                                            border-radius: 10px;
                                            padding: 10px;
                                            border: 1px solid rgba(45, 212, 191, 0.5);
                                            min-height: 70px;
                                            white-space: pre-wrap;
                                            font-size: 12px;
                                            color: #ccfbf1;
                                        "
                                    >
                                        { (*query_answer).clone() }
                                    </div>

                                    <div style="margin-top: 10px;">
                                        <button
                                            onclick={on_toggle_matches}
                                            style="
                                                padding: 6px 11px;
                                                font-size: 11px;
                                                border-radius: 999px;
                                                border: 1px solid rgba(129, 140, 248, 0.7);
                                                background: rgba(15, 23, 42, 0.9);
                                                color: #c7d2fe;
                                                cursor: pointer;
                                                display: inline-flex;
                                                align-items: center;
                                                gap: 6px;
                                            "
                                        >
                                            <span>{ if *matches_open { "📚 Hide retrieved chunks" } else { "📚 Show retrieved chunks" } }</span>
                                            <span style="padding: 1px 6px; border-radius: 999px; background: rgba(129, 140, 248, 0.25); font-size: 10px;">
                                                { query_matches.len() }
                                            </span>
                                        </button>

                                        {
                                            if *matches_open {
                                                let query_matches_val = (*query_matches).clone();
                                                let selected_match_state = selected_match.clone();

                                                html! {
                                                    <div style="margin-top: 8px; max-height: 190px; overflow: auto;">
                                                        <table style="width: 100%; border-collapse: collapse; font-size: 11px;">
                                                            <thead>
                                                                <tr style="background: rgba(30, 64, 175, 0.7);">
                                                                    <th style="border: 1px solid rgba(148, 163, 253, 0.7); padding: 4px; text-align: right; font-weight: 500;">{ "Score" }</th>
                                                                    <th style="border: 1px solid rgba(148, 163, 253, 0.7); padding: 4px; text-align: left; font-weight: 500;">{ "Source" }</th>
                                                                    <th style="border: 1px solid rgba(148, 163, 253, 0.7); padding: 4px; text-align: left; font-weight: 500;">{ "ID" }</th>
                                                                </tr>
                                                            </thead>
                                                            <tbody>
                                                                {
                                                                    for query_matches_val.into_iter().map(move |m| {
                                                                        let selected_match_state = selected_match_state.clone();
                                                                        let row_match = m.clone();
                                                                        let onclick = Callback::from(move |_| {
                                                                            selected_match_state.set(Some(row_match.clone()));
                                                                        });

                                                                        html! {
                                                                            <tr
                                                                                {onclick}
                                                                                style="
                                                                                    cursor: pointer;
                                                                                    background: rgba(15, 23, 42, 0.9);
                                                                                "
                                                                            >
                                                                                <td style="border: 1px solid rgba(30, 64, 175, 0.7); padding: 4px; text-align: right; color: #fbbf24;">
                                                                                    { format!("{:.4}", m.score) }
                                                                                </td>
                                                                                <td style="border: 1px solid rgba(30, 64, 175, 0.7); padding: 4px; color: #e5e7eb;">
                                                                                    { m.source.clone().unwrap_or_else(|| "(unknown)".to_string()) }
                                                                                </td>
                                                                                <td style="border: 1px solid rgba(30, 64, 175, 0.7); padding: 4px; font-family: monospace; color: #a5b4fc;">
                                                                                    { shorten_id(&m.id) }
                                                                                </td>
                                                                            </tr>
                                                                        }
                                                                    })
                                                                }
                                                            </tbody>
                                                        </table>
                                                    </div>
                                                }
                                            } else {
                                                html! {}
                                            }
                                        }
                                    </div>
                                </div>

                                
                                <div style="flex: 1; min-width: 0;">
                                    <h4 style="margin: 0 0 4px 0; font-size: 13px; color: #e0f2fe;">
                                        { "Selected chunk" }
                                    </h4>
                                    {
                                        if let Some(m) = &*selected_match {
                                            let src = m.source.clone().unwrap_or_else(|| "(unknown source)".to_string());
                                            let text = m.text.clone().unwrap_or_else(|| "(no text available)".to_string());

                                            html! {
                                                <div
                                                    style="
                                                        background: radial-gradient(circle at top left, rgba(250, 250, 250, 0.06), rgba(15, 23, 42, 0.98));
                                                        border-radius: 10px;
                                                        border: 1px solid rgba(148, 163, 253, 0.5);
                                                        padding: 9px;
                                                        max-height: 220px;
                                                        overflow: auto;
                                                        font-size: 11px;
                                                    "
                                                >
                                                    <p style="font-weight: 600; margin: 0 0 4px 0; color: #c7d2fe;">
                                                        { format!("Source: {}", src) }
                                                    </p>
                                                    <p style="font-size: 10px; color: #9ca3af; margin: 0 0 6px 0;">
                                                        { format!("Score: {:.4}", m.score) }
                                                    </p>
                                                    <pre style="white-space: pre-wrap; font-size: 11px; color: #e5e7eb; margin: 0;">
                                                        { text }
                                                    </pre>
                                                </div>
                                            }
                                        } else {
                                            html! {
                                                <div
                                                    style="
                                                        background: rgba(15, 23, 42, 0.95);
                                                        border-radius: 10px;
                                                        border: 1px dashed rgba(148, 163, 253, 0.4);
                                                        padding: 10px;
                                                        font-size: 11px;
                                                        color: #9ca3af;
                                                        min-height: 80px;
                                                        display: flex;
                                                        align-items: center;
                                                    "
                                                >
                                                    { "Click a row in the matches table to preview the underlying chunk text here." }
                                                </div>
                                            }
                                        }
                                    }
                                </div>
                            </div>
                        </div>
                    </div>

                    
                    <div
                        style="
                            background: radial-gradient(circle at bottom right, rgba(251, 191, 36, 0.14), rgba(15, 23, 42, 0.98));
                            border-radius: 14px;
                            padding: 14px 16px 12px 16px;
                            border: 1px solid rgba(251, 191, 36, 0.5);
                            box-shadow: 0 10px 24px rgba(88, 28, 135, 0.6);
                            display: flex;
                            flex-direction: column;
                            gap: 10px;
                        "
                    >
                        <div style="display: flex; justify-content: space-between; align-items: center; gap: 8px;">
                            <div>
                                <h3 style="margin: 0 0 2px 0; font-size: 15px; font-weight: 600;">
                                    { "Inspector Panel" }
                                </h3>
                                <p style="margin: 0; font-size: 12px; color: #fed7aa;">
                                    { "Peek under the hood: see exact JSON payloads coming back from your Cloudflare Worker." }
                                </p>
                            </div>
                            <span style="font-size: 18px;">{ "🧪" }</span>
                        </div>

                        <div
                            style="
                                font-size: 11px;
                                color: #fde68a;
                                background: rgba(30, 64, 175, 0.7);
                                border-radius: 8px;
                                padding: 6px 8px;
                                border: 1px solid rgba(251, 191, 36, 0.7);
                            "
                        >
                            { "Note: This front-end runs anywhere (Hostek, Pages, etc.) and calls your docqa-worker over HTTPS." }
                        </div>

                        <div>
                            <h4 style="margin: 0 0 4px 0; font-size: 13px; color: #e5e7eb;">
                                { "Query debug (raw JSON from Worker)" }
                            </h4>
                            <pre
                                style="
                                    margin: 0;
                                    white-space: pre-wrap;
                                    background: rgba(15, 23, 42, 0.95);
                                    padding: 8px;
                                    border-radius: 8px;
                                    border: 1px solid rgba(148, 163, 253, 0.35);
                                    max-height: 260px;
                                    overflow: auto;
                                    font-size: 11px;
                                    color: #e5e7eb;
                                "
                            >
                                { (*query_raw).clone() }
                            </pre>
                        </div>

                        <div style="font-size: 11px; color: #9ca3af; margin-top: 2px;">
                            <p style="margin: 0 0 2px 0;">
                                { "Try uploading two themed docs (e.g., 'Pocket Compass History' + 'Everyday AI Assistants') and ask comparison questions:" }
                            </p>
                            <ul style="margin: 0 0 0 16px; padding: 0;">
                                <li>{ "“Summarize both documents in a single paragraph.”" }</li>
                                <li>{ "“Compare how each document talks about ‘guidance’ or ‘navigation’.”" }</li>
                                <li>{ "“Which document sounds more practical for everyday users?”" }</li>
                            </ul>
                        </div>
                    </div>
                </div>
            </div>
        </div>
    }
}

fn main() {
    yew::Renderer::<App>::new().render();
}