import { unzipSync, strFromU8 } from "fflate";

// --------- CORS helper ----------
function corsHeaders() {
  return {
    "Access-Control-Allow-Origin": "*",
    "Access-Control-Allow-Methods": "POST, OPTIONS",
    "Access-Control-Allow-Headers": "Content-Type",
  };
}

// --------- JSON error helper ----------
function jsonError(message, status = 500) {
  return new Response(JSON.stringify({ error: message }), {
    status,
    headers: {
      "Content-Type": "application/json",
      ...corsHeaders(),
    },
  });
}

// --------- Simple chunker ----------
function chunkText(text, maxChars = 2000) {
  const chunks = [];
  let i = 0;
  while (i < text.length) {
    chunks.push(text.slice(i, i + maxChars));
    i += maxChars;
  }
  return chunks;
}

// --------- TXT extraction ----------
async function extractTxtText(file) {
  return await file.text();
}

// --------- REAL DOCX extraction (fflate + XML scrape) ----------
async function extractDocxText(file) {
  const buf = await file.arrayBuffer();
  const u8 = new Uint8Array(buf);

  const files = unzipSync(u8);
  const docXmlBytes =
    files["word/document.xml"] || files["word/document2.xml"];

  if (!docXmlBytes) {
    throw new Error("DOCX missing word/document.xml");
  }

  let xml = strFromU8(docXmlBytes);

  // Paragraphs & tabs → newlines and tabs
  xml = xml.replace(/<\/w:p>/g, "\n");
  xml = xml.replace(/<w:tab[^>]*\/>/g, "\t");

  // Strip tags
  xml = xml.replace(/<[^>]+>/g, " ");

  // Normalize whitespace
  xml = xml.replace(/\s+/g, " ").trim();

  return xml;
}

// --------- OpenAI helpers (via fetch) ----------
async function getEmbeddings(env, texts) {
  const resp = await fetch("https://api.openai.com/v1/embeddings", {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      Authorization: `Bearer ${env.OPENAI_API_KEY}`,
    },
    body: JSON.stringify({
      model: "text-embedding-3-small",
      input: texts,
    }),
  });

  if (!resp.ok) {
    const body = await resp.text();
    throw new Error(`OpenAI embeddings error: ${body}`);
  }

  const data = await resp.json();
  return data.data.map((row) => row.embedding);
}

async function getChatAnswer(env, question, context) {
  const resp = await fetch("https://api.openai.com/v1/chat/completions", {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      Authorization: `Bearer ${env.OPENAI_API_KEY}`,
    },
    body: JSON.stringify({
      model: "gpt-4.1-mini",
      messages: [
        {
          role: "system",
          content:
            "You are a helpful assistant that answers questions based on provided document context.",
        },
        {
          role: "user",
          content:
            `Context from documents:\n\n${context}\n\n` +
            `Question: ${question}\n\n` +
            `Answer clearly and concisely. If the context does not contain the answer, say so.`,
        },
      ],
      temperature: 0.2,
    }),
  });

  if (!resp.ok) {
    const body = await resp.text();
    throw new Error(`OpenAI chat error: ${body}`);
  }

  const data = await resp.json();
  return data.choices?.[0]?.message?.content || "I could not generate an answer.";
}

// --------- Worker entry ----------
export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);

    // CORS preflight
    if (request.method === "OPTIONS") {
      return new Response(null, {
        status: 204,
        headers: corsHeaders(),
      });
    }

    // ==========================
    // /api/upload  →  ingest only
    // ==========================
    if (request.method === "POST" && url.pathname === "/api/upload") {
      if (!env.OPENAI_API_KEY) {
        return jsonError(
          "OPENAI_API_KEY not configured. Set it with `wrangler secret put OPENAI_API_KEY`.",
          500
        );
      }
      if (!env.VECTORIZE) {
        return jsonError(
          "VECTORIZE binding not available. Check wrangler.jsonc vectorize config.",
          500
        );
      }

      let form;
      try {
        form = await request.formData();
      } catch (err) {
        return jsonError("Failed to parse form-data.", 400);
      }

      const files = form.getAll("file");
      if (!files || files.length === 0) {
        return jsonError("No files uploaded. Use form-data 'file' fields.", 400);
      }

      // 1) Extract text from each supported file
      const docs = [];
      for (const file of files) {
        if (!file || typeof file.name !== "string") continue;

        const filename = file.name;
        const lower = filename.toLowerCase();

        let text = "";
        if (lower.endsWith(".txt")) {
          text = await extractTxtText(file);
        } else if (lower.endsWith(".docx")) {
          text = await extractDocxText(file);
        } else {
          continue;
        }

        if (text.trim().length > 0) {
          docs.push({ filename, text });
        }
      }

      if (docs.length === 0) {
        return jsonError("No supported TXT/DOCX files with text content.", 400);
      }

      // 2) Chunk all docs
      const allChunks = [];
      for (const doc of docs) {
        const pieces = chunkText(doc.text);
        const baseId = crypto.randomUUID();
        for (let i = 0; i < pieces.length; i++) {
          allChunks.push({
            id: `${baseId}-${i}`, // under Vectorize's 64-byte limit
            text: pieces[i],
            source: doc.filename,
          });
        }
      }

      if (allChunks.length === 0) {
        return jsonError("No chunks generated from documents.", 400);
      }

      try {
        // 3) Embed all chunks
        const embeddings = await getEmbeddings(
          env,
          allChunks.map((c) => c.text)
        );

        const vectorsToUpsert = embeddings.map((embedding, idx) => ({
          id: allChunks[idx].id,
          values: embedding,
          metadata: {
            text: allChunks[idx].text,
            source: allChunks[idx].source,
            createdAt: new Date().toISOString(),
          },
        }));

        // 4) Upsert into Vectorize
        await env.VECTORIZE.upsert(vectorsToUpsert);

        const payload = {
          message: "Documents uploaded and indexed successfully.",
          uploadedFiles: docs.map((d) => d.filename),
          totalChunks: allChunks.length,
        };

        return new Response(JSON.stringify(payload, null, 2), {
          status: 200,
          headers: {
            "Content-Type": "application/json",
            ...corsHeaders(),
          },
        });
      } catch (err) {
        console.error("Upload Error:", err);
        return jsonError(`Upload Error: ${err}`, 500);
      }
    }

    // ==========================
    // /api/query  →  query only
    // ==========================
    if (request.method === "POST" && url.pathname === "/api/query") {
      if (!env.OPENAI_API_KEY) {
        return jsonError(
          "OPENAI_API_KEY not configured. Set it with `wrangler secret put OPENAI_API_KEY`.",
          500
        );
      }
      if (!env.VECTORIZE) {
        return jsonError(
          "VECTORIZE binding not available. Check wrangler.jsonc vectorize config.",
          500
        );
      }

      let form;
      try {
        form = await request.formData();
      } catch (err) {
        return jsonError("Failed to parse form-data.", 400);
      }

      const question = (form.get("question") || "").toString().trim();
      if (!question) {
        return jsonError("Question is required in form-data 'question'.", 400);
      }

      try {
        // 1) Embed the question
        const [qVector] = await getEmbeddings(env, [question]);

        // 2) Query Vectorize
        const searchResult = await env.VECTORIZE.query(qVector, {
          topK: 5,
          returnMetadata: "all",
        });

        const matches = searchResult.matches || [];
        const contextPieces = matches
          .map((m) => (m.metadata && m.metadata.text ? m.metadata.text : ""))
          .filter((t) => t.trim().length > 0);

        const context =
          contextPieces.length > 0
            ? contextPieces.join("\n\n---\n\n")
            : "No relevant context found in the stored documents.";

        // 3) Ask OpenAI with retrieved context
        const answerText = await getChatAnswer(env, question, context);

        const payload = {
          question,
          answer: answerText,
          vectorMatches: matches.map((m) => ({
            id: m.id,
            score: m.score,
            source: m.metadata?.source,
          })),
        };

        return new Response(JSON.stringify(payload, null, 2), {
          status: 200,
          headers: {
            "Content-Type": "application/json",
            ...corsHeaders(),
          },
        });
      } catch (err) {
        console.error("Query Error:", err);
        return jsonError(`Query Error: ${err}`, 500);
      }
    }

    // Fallback for other routes
    return new Response("Not found", {
      status: 404,
      headers: corsHeaders(),
    });
  },
};