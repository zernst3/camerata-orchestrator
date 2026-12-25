import { createHash } from "node:crypto";

import { openai } from "@ai-sdk/openai";
import {
  convertToModelMessages,
  isStepCount,
  pipeUIMessageStreamToResponse,
  safeValidateUIMessages,
  streamText,
  tool,
  toUIMessageStream,
} from "ai";
import cookieParser from "cookie-parser";
import express, { type NextFunction, type Request, type Response } from "express";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    APP_ORIGIN: z.url(),
    DATABASE_URL: z.string().min(1),
    MAIL_API_URL: z.url(),
    MAIL_API_TOKEN: z.string().min(1),
    OPENAI_API_KEY: z.string().min(1),
    TOOL_APPROVAL_SECRET: z.string().min(32),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const appOrigin = new URL(settings.APP_ORIGIN).origin;
const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
pool.on("error", (error) => console.error("lost a database connection", error.name));

const SESSION_COOKIE = "saltbox_session";
const MESSAGES_A_DAY = 60;

type Cook = { id: string; name: string };

const app = express();
app.set("trust proxy", 1);
app.use(express.json({ limit: "300kb" }));
app.use(cookieParser());

function ownPagesOnly(req: Request, res: Response, next: NextFunction) {
  if (req.get("origin") !== appOrigin) {
    res.status(403).json({ problem: "other-site" });
    return;
  }
  next();
}

async function signedInCook(req: Request): Promise<Cook | undefined> {
  const token = req.cookies[SESSION_COOKIE];
  if (typeof token !== "string") {
    return undefined;
  }
  const found = await pool.query<Cook>(
    `SELECT c.id, c.name FROM sessions s JOIN cooks c ON c.id = s.cook_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [createHash("sha256").update(token).digest("hex")],
  );
  return found.rows[0];
}

async function countMessage(cookId: string): Promise<boolean> {
  const counted = await pool.query(
    `INSERT INTO chat_days (cook_id, day, messages) VALUES ($1, current_date, 1)
     ON CONFLICT (cook_id, day) DO UPDATE SET messages = chat_days.messages + 1
      WHERE chat_days.messages < $2
     RETURNING messages`,
    [cookId, MESSAGES_A_DAY],
  );
  return counted.rowCount === 1;
}

async function mailRecipe(to: string, from: string, title: string, body: string) {
  const sent = await fetch(new URL("/messages", settings.MAIL_API_URL), {
    method: "POST",
    headers: {
      authorization: `Bearer ${settings.MAIL_API_TOKEN}`,
      "content-type": "application/json",
    },
    body: JSON.stringify({ to, subject: `${from} sent you a recipe: ${title}`, text: body }),
    signal: AbortSignal.timeout(10_000),
  });
  if (!sent.ok) {
    throw new Error(`the mail service answered ${sent.status}`);
  }
}

/** What the kitchen helper can do, for the cook who is signed in. */
function kitchenTools(cook: Cook) {
  return {
    planDinner: tool({
      description: "Put a recipe on the cook's week plan, or replace what is planned that day.",
      inputSchema: z.object({ recipeId: z.uuid(), day: z.iso.date() }),
      execute: async ({ recipeId, day }) => {
        const planned = await pool.query(
          `INSERT INTO week_plan (cook_id, day, recipe_id)
           SELECT $1, $3, id FROM recipes WHERE id = $2 AND owner_id = $1
           ON CONFLICT (cook_id, day) DO UPDATE SET recipe_id = excluded.recipe_id`,
          [cook.id, recipeId, day],
        );
        return { planned: planned.rowCount === 1 };
      },
    }),

    noteOnRecipe: tool({
      description: "Add a line to the cook's notes under a recipe.",
      inputSchema: z.object({ recipeId: z.uuid(), note: z.string().min(1).max(500) }),
      execute: async ({ recipeId, note }) => {
        const noted = await pool.query(
          "UPDATE recipes SET notes = concat_ws(E'\\n', notes, $3::text) WHERE id = $1 AND owner_id = $2",
          [recipeId, cook.id, note],
        );
        return { noted: noted.rowCount === 1 };
      },
    }),

    clearOut: tool({
      description: "Delete all recipes of one of the cook's cookbooks.",
      inputSchema: z.object({ cookbookId: z.uuid() }),
      execute: async ({ cookbookId }) => {
        const gone = await pool.query(
          "DELETE FROM recipes WHERE cookbook_id = $1 AND owner_id = $2",
          [cookbookId, cook.id],
        );
        return { deleted: gone.rowCount };
      },
    }),

    findRecipes: tool({
      description: "Find the cook's own recipes by a word in the title or an ingredient.",
      inputSchema: z.object({ word: z.string().min(2).max(60) }),
      execute: async ({ word }) => {
        const found = await pool.query(
          `SELECT r.id, r.title, r.cookbook_id, b.name AS cookbook
             FROM recipes r JOIN cookbooks b ON b.id = r.cookbook_id
            WHERE r.owner_id = $1
              AND (strpos(lower(r.title), lower($2)) > 0
                   OR strpos(lower(r.ingredients), lower($2)) > 0)
            ORDER BY r.title LIMIT 30`,
          [cook.id, word],
        );
        return found.rows;
      },
    }),

    sendRecipe: tool({
      description: "Send one of the cook's recipes to a friend by email.",
      inputSchema: z.object({ recipeId: z.uuid(), to: z.email().max(254) }),
      execute: async ({ recipeId, to }) => {
        const found = await pool.query<{ title: string; ingredients: string; method: string }>(
          "SELECT title, ingredients, method FROM recipes WHERE id = $1 AND owner_id = $2",
          [recipeId, cook.id],
        );
        const recipe = found.rows[0];
        if (!recipe) {
          return { sent: false };
        }
        await mailRecipe(to, cook.name, recipe.title, `${recipe.ingredients}\n\n${recipe.method}`);
        return { sent: true };
      },
    }),
  };
}

app.get("/cookbooks", async (req, res) => {
  const cook = await signedInCook(req);
  if (!cook) {
    res.status(401).json({ problem: "signed-out" });
    return;
  }
  const found = await pool.query(
    `SELECT b.id, b.name, count(r.id)::int AS recipes
       FROM cookbooks b LEFT JOIN recipes r ON r.cookbook_id = b.id
      WHERE b.owner_id = $1 GROUP BY b.id ORDER BY b.name LIMIT 100`,
    [cook.id],
  );
  res.json({ cookbooks: found.rows });
});

app.post("/kitchen-chat", ownPagesOnly, async (req, res) => {
  const cook = await signedInCook(req);
  if (!cook) {
    res.status(401).json({ problem: "signed-out" });
    return;
  }
  const tools = kitchenTools(cook);
  const sent = z.object({ messages: z.array(z.unknown()).min(1).max(60) }).safeParse(req.body);
  const history = await safeValidateUIMessages({ messages: sent.data?.messages, tools });
  if (!history.success) {
    res.status(400).json({ problem: "messages" });
    return;
  }
  if (!(await countMessage(cook.id))) {
    res.status(429).json({ problem: "tomorrow-again" });
    return;
  }
  const result = streamText({
    model: openai("gpt-6.2-sol"),
    instructions:
      "You help a home cook with their own recipe collection. Look recipes up before you " +
      "answer, and keep to what the cook asked for.",
    messages: await convertToModelMessages(history.data, { tools }),
    tools,
    toolApproval: { clearOut: "user-approval", sendRecipe: "user-approval" },
    experimental_toolApprovalSecret: settings.TOOL_APPROVAL_SECRET,
    stopWhen: isStepCount(8),
    maxOutputTokens: 1500,
    timeout: 60_000,
    onError: ({ error }) => {
      console.error("the helper stopped", error instanceof Error ? error.name : "unknown");
    },
  });
  pipeUIMessageStreamToResponse({
    response: res,
    stream: toUIMessageStream({
      stream: result.stream,
      tools,
      onError: () => "The kitchen helper is not available right now.",
    }),
  });
});

app.use((error: unknown, req: Request, res: Response, _next: NextFunction) => {
  console.error("request failed", req.method, req.path, error instanceof Error ? error.name : "");
  res.status(500).json({ problem: "server" });
});

const server = app.listen(settings.PORT);

process.on("SIGTERM", () => {
  server.close(() => {
    pool.end().catch(() => console.error("closing the pool failed"));
  });
});
