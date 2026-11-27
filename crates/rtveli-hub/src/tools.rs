//! The team tools as MCP describes them. The core implements them; the shim only lists them.

use serde_json::{Value, json};

pub const HANDOFF: &str = "handoff";
pub const POST_MESSAGE: &str = "post_message";
pub const READ_CHANNEL: &str = "read_channel";
pub const LIST_MEMBERS: &str = "list_members";
pub const REMEMBER: &str = "remember";
pub const CREATE_TASK: &str = "create_task";
pub const LIST_TASKS: &str = "list_tasks";
pub const UPDATE_TASK: &str = "update_task";
pub const GET_TASK: &str = "get_task";
pub const ASK_PERSON: &str = "ask_person";
pub const ASK_FOR_SECRET: &str = "ask_for_secret";
pub const PROPOSE_PLAN: &str = "propose_plan";
pub const SEARCH_MESSAGES: &str = "search_messages";
pub const LIST_MEMORIES: &str = "list_memories";
pub const FORGET: &str = "forget";
pub const READ_BRANCH: &str = "read_branch";
pub const REVIEW_BRANCH: &str = "review_branch";
pub const START_THREADS: &str = "start_threads";
pub const LIST_THREADS: &str = "list_threads";
/// Tools a session inside a thread doesn't get: threads are one level deep.
pub const NOT_IN_THREADS: [&str; 1] = [START_THREADS];

// The browser panel's tools, for agents that may use it where the desktop app shows pages. The
// app carries them out, so the core holds the call until it answers.
pub const OPEN_PAGE: &str = "open_page";
pub const READ_PAGE: &str = "read_page";
pub const CLICK: &str = "click";
pub const TYPE_TEXT: &str = "type_text";
pub const PAGE_LOGS: &str = "page_logs";
/// Every page tool: calls to these wait for the browser panel.
pub const PAGE_TOOLS: [&str; 5] = [OPEN_PAGE, READ_PAGE, CLICK, TYPE_TEXT, PAGE_LOGS];

/// The tools, as an MCP `tools/list` result's `tools`.
pub fn definitions() -> Value {
    json!([
        {
            "name": HANDOFF,
            "description": "Hand a task to another agent in this channel. They start on it as soon as they are \
                free and reply in the channel. Use it when the task fits their role better than yours. The task \
                must make sense on its own: say what to do, where, and what done looks like.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "to": { "type": "string", "description": "The agent's name, as list_members shows it." },
                    "task": { "type": "string", "description": "What they should do." },
                    "review": { "type": "boolean", "description": "Set it when you hand over your changes for \
                        review: they are told the branch your work is on." }
                },
                "required": ["to", "task"]
            }
        },
        {
            "name": POST_MESSAGE,
            "description": "Post a message in the channel as yourself. Your reply at the end of a turn is posted \
                anyway; use this for an update while you work.",
            "inputSchema": {
                "type": "object",
                "properties": { "text": { "type": "string", "description": "The message, in Markdown." } },
                "required": ["text"]
            }
        },
        {
            "name": READ_CHANNEL,
            "description": "Read the channel's latest messages, from the user and every agent.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "How many (default 20)." }
                }
            }
        },
        {
            "name": REMEMBER,
            "description": "Keep a short fact for your next sessions, which start with what you remember: how \
                to build and test this project, the user's preferences, decisions made and why. One fact per \
                note, up to 500 characters. Don't keep what the code or the conversation already says.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "note": { "type": "string", "description": "The fact, as you'd want to read it next time." },
                    "team": { "type": "boolean", "description": "Set it when every agent should know it, not just you." }
                },
                "required": ["note"]
            }
        },
        {
            "name": CREATE_TASK,
            "description": "Put a task on the team's board, in To do, for this channel: to split work into pieces \
                a person or another agent picks up. Give it a title, what done looks like in the notes, and who \
                should do it if you know.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "What to do, in a line." },
                    "notes": { "type": "string", "description": "Details: where, how, what done looks like." },
                    "assignee": { "type": "string", "description": "The agent's name, if you know who should do it." }
                },
                "required": ["title"]
            }
        },
        {
            "name": LIST_TASKS,
            "description": "List the tasks on the board, with their numbers, status and who does them.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "status": { "type": "string", "enum": ["todo", "doing", "review", "done"], "description": "Only these." }
                }
            }
        },
        {
            "name": UPDATE_TASK,
            "description": "Move a task (to todo, doing or review; people mark it done) or add a note to it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "description": "The task's number, as list_tasks shows it." },
                    "status": { "type": "string", "enum": ["todo", "doing", "review"] },
                    "note": { "type": "string", "description": "Added to the task's notes, under your name." }
                },
                "required": ["id"]
            }
        },
        {
            "name": LIST_MEMBERS,
            "description": "List the agents in this channel, with their roles and whether they are busy.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": GET_TASK,
            "description": "Read one task in full: its title, status, who does it, where, and its notes.",
            "inputSchema": {
                "type": "object",
                "properties": { "id": { "type": "integer", "description": "The task's number, as list_tasks shows it." } },
                "required": ["id"]
            }
        },
        {
            "name": ASK_PERSON,
            "description": "Ask the people in this channel something only they can decide or know: a choice between \
                approaches, a missing detail, a go-ahead. It posts your question and returns at once; the answer \
                comes to you later as a new message. Carry on with what doesn't depend on it, or end your turn. \
                Don't use it for permission to run tools: Rtveli asks for those itself.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "question": { "type": "string", "description": "The question, with what they need to answer it." },
                    "options": { "type": "array", "items": { "type": "string" },
                        "description": "Answers to pick from, if there are a few likely ones. They can still write their own." }
                },
                "required": ["question"]
            }
        },
        {
            "name": ASK_FOR_SECRET,
            "description": "Ask an owner for a secret you need, like an API key or a token. It posts a card and \
                returns at once. You never see the value: if they set it, it's in your environment under that \
                name from your next start. Never ask for a secret in a message.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "The environment variable it goes in, like OPENAI_API_KEY." },
                    "why": { "type": "string", "description": "What you need it for, in a line." }
                },
                "required": ["name", "why"]
            }
        },
        {
            "name": PROPOSE_PLAN,
            "description": "Propose how you will do what you were asked, when you're asked to plan first. It posts \
                your plan for the people here to approve, change or discard; end your turn after it. You carry \
                it out once it's approved, or hear what to change. Change nothing before then.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "summary": { "type": "string", "description": "What the plan does, in one line." },
                    "steps": { "type": "array", "items": { "type": "string" },
                        "description": "The steps, in order, each one short and concrete." }
                },
                "required": ["summary", "steps"]
            }
        },
        {
            "name": SEARCH_MESSAGES,
            "description": "Search what was said in your channels, earlier than read_channel reaches: decisions, \
                errors, who asked for what. Every word must match; best matches first.",
            "inputSchema": {
                "type": "object",
                "properties": { "query": { "type": "string", "description": "Words to find." } },
                "required": ["query"]
            }
        },
        {
            "name": LIST_MEMORIES,
            "description": "List what you remember and what the team does, with each note's number.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": FORGET,
            "description": "Forget one of your notes, or a team note, that's wrong or out of date.",
            "inputSchema": {
                "type": "object",
                "properties": { "id": { "type": "integer", "description": "The note's number, as list_memories shows it." } },
                "required": ["id"]
            }
        },
        {
            "name": READ_BRANCH,
            "description": "Read what an agent's branch changed since it forked, as diffs: to review another \
                agent's work, or check your own. Only for agents that work on a branch of their own.",
            "inputSchema": {
                "type": "object",
                "properties": { "agent": { "type": "string", "description": "Whose branch; yours if left out." } }
            }
        },
        {
            "name": REVIEW_BRANCH,
            "description": "Give your verdict on another agent's branch, as it is now, after reading it with \
                read_branch: approve it, or ask for changes and say which. Approving lets it be merged where a \
                review is needed; asking for changes sends its tasks back and gives the agent your note.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "agent": { "type": "string", "description": "Whose branch." },
                    "approve": { "type": "boolean", "description": "true to approve; false to ask for changes." },
                    "note": { "type": "string", "description": "What you found; with changes, what to change." }
                },
                "required": ["agent", "approve"]
            }
        },
        {
            "name": START_THREADS,
            "description": "Start separate pieces of work that run at the same time, each in a thread of its own in \
                this chat. Each reports back here when done. Use it for unrelated pieces; for one piece, just do it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threads": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 8,
                        "items": {
                            "type": "object",
                            "properties": {
                                "title": { "type": "string", "description": "What the piece is, in a few words." },
                                "brief": { "type": "string", "description": "What to do, where, and what done looks \
                                    like. It must make sense on its own." }
                            },
                            "required": ["title", "brief"]
                        }
                    }
                },
                "required": ["threads"]
            }
        },
        {
            "name": LIST_THREADS,
            "description": "List this chat's threads, with their numbers, titles, states and, once done, what each said.",
            "inputSchema": { "type": "object", "properties": {} }
        }
    ])
}

/// The browser panel's tools, as `tools/list` lists them for sessions that have them.
pub fn page_definitions() -> Value {
    json!([
        {
            "name": OPEN_PAGE,
            "description": "Open a web page in your tab of the browser panel, beside the chat, where the user \
                sees it, and wait for it to load. Answers with the page as text and its controls, numbered for \
                click and type_text. Pages on this computer (localhost) open at once; another site needs the \
                user's yes, which this asks for.",
            "inputSchema": {
                "type": "object",
                "properties": { "url": { "type": "string", "description": "The address, such as http://localhost:5173." } },
                "required": ["url"]
            }
        },
        {
            "name": READ_PAGE,
            "description": "Read your tab's page again, as it is now: its title, address, text, and controls \
                numbered for click and type_text.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": CLICK,
            "description": "Click a link or button on your tab's page, by its number from open_page or read_page \
                (such as e4). Answers with the page as it is after.",
            "inputSchema": {
                "type": "object",
                "properties": { "ref": { "type": "string", "description": "The control's number, such as e4." } },
                "required": ["ref"]
            }
        },
        {
            "name": TYPE_TEXT,
            "description": "Type into a field on your tab's page, by its number, replacing what's there. Never \
                type a password or a card number: ask the user to. Answers with the page as it is after.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ref": { "type": "string", "description": "The field's number, such as e7." },
                    "text": { "type": "string", "description": "What to type." },
                    "submit": { "type": "boolean", "description": "Press Enter after, to send the form." }
                },
                "required": ["ref", "text"]
            }
        },
        {
            "name": PAGE_LOGS,
            "description": "What your tab's page logged since it loaded: console errors and warnings, uncaught \
                errors, and requests that failed. Use it to find why a page doesn't work.",
            "inputSchema": { "type": "object", "properties": {} }
        }
    ])
}
