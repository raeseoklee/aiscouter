const HELP_EN = {
  user: [
    {
      id: "start",
      title: "Getting started",
      blocks: [
        ["p", "aiscouter shows the usage limits of Claude and ChatGPT/Codex subscription accounts on one page. For each account you see how much of the 5-hour and weekly limits is used, when they reset and who is using the account right now."],
        ["p", "This is the user manual. Names of screens and buttons are written in double quotes, exactly as the page shows them."]
      ],
      sub: [
        {
          id: "sign-in",
          title: "Signing in and joining",
          blocks: [
            ["ol", [
              "Get an invite link from an admin or a group manager. The link works once and for 7 days.",
              "Open the link, choose a \"Name\" and a \"Password\", then press \"Join and start\". Other people on this hub see the name. The password needs at least 10 characters.",
              "From then on, enter your \"Email\" and \"Password\" on the \"Sign in\" page."
            ]],
            ["note", "\"This invite link no longer works\" means the link has expired or has been used. Ask the person who invited you for a new one."],
            ["note", "Forgot your password? Ask an admin for a password reset link. It works once and for 24 hours."],
            ["p", "A session ends after 7 days without use or 30 days after signing in. You then see \"Please sign in again\"; after signing in you continue where you were."]
          ]
        },
        {
          id: "screen",
          title: "The page",
          blocks: [
            ["img", "main", "The main screen. (1) Summary cards (2) Accounts grouped by state (here \"Usable now\") (3) Your own in-use mark (4) The \"Start using\" button"],
            ["ul", [
              "Top bar: \"Usage\", \"Admin\" or \"Manage group\" if you have that role, \"My accounts\", \"Monitor mode\", the bell and your name menu.",
              "Summary cards: the current situation in numbers.",
              "Account list: the accounts, grouped by state.",
              "Right column: \"Use by hour this week\" and \"Opening soon\".",
              "Bottom: \"Week in review\" with use per day, use by hour and use by account. Move between weeks with \"Previous week\" and \"Next week\"."
            ]],
            ["p", "Your name menu has \"My notices\", \"Change password\", \"Signed-in devices\", \"Automatic in-use\" and \"Sign out\". The page language (\"English\" or \"한국어\") and the theme (\"Light\" or \"Dark\") are buttons in the top bar. Each person's choice is remembered separately."],
            ["p", "The page updates by itself. If \"A new version is out. Reload to use it.\" appears, press \"Reload\"."]
          ]
        },
        {
          id: "api-keys",
          title: "API spending",
          blocks: [
            ["p", "API keys of OpenRouter and LiteLLM have a section of their own, \"API spending\". One key is one account."],
            ["term", [
              ["Spent / budget","What was spent in the current budget period, and the budget. The bar shows how much of it is used."],
              ["No budget","The key has no budget: only amounts, no percentage."],
              ["Never resets","The budget of this key is not filled up again."]
            ]],
            ["note", "LiteLLM calculates its amounts itself; the bill can differ."],
            ["p", "API keys have no in-use mark."]
          ]
        },
        {
          id: "limits",
          title: "5-hour and weekly limits",
          blocks: [
            ["term", [
              ["5h","The short limit. It resets 5 hours after the first use."],
              ["Weekly","The limit for one week. Each account resets at its own fixed time."],
              ["Used","How much of the limit is used, in percent. At 100% the page shows \"Full\"."],
              ["Resets in","Time left until the next reset. The reset time is shown as well."],
              ["idle","Nothing used in this window yet."],
              ["not applicable","The account has no such limit. It is not shown as 0%."],
              ["Per-model weekly","Weekly use per model, in small print beside the weekly number."],
              ["Reset credit","How many reset credits a Codex account has, and when they expire. This is information only; use a credit in Codex itself."]
            ]],
            ["p", "When an account looks set to run out before its reset at the current rate, the expected time is shown under the bar, for example \"Out ~16:40\". In monitor mode it is beside the reset time."],
            ["p", "The expected time comes from recent use: the last hour for the 5-hour limit, the last 24 hours for the weekly limit and the limit of an API key. Nothing is shown while the records since the reset are shorter than that (under 30 minutes for the 5-hour limit, under 24 hours for the others). It moves when the pace changes. Nothing is shown when there are too few records, or when the limit should last until the reset."],
            ["p", "An opened account shows its \"Weekly pace\" and tells you whether the limit is reached before the reset at the current rate."]
          ]
        },
        {
          id: "states",
          title: "Account states",
          blocks: [
            ["p", "The list groups accounts by state."],
            ["term", [
              ["Usable now","Ready to use. Most weekly room first."],
              ["Waiting for reset","The limit is used up and the account waits for its reset. Soonest to open first, with the time it opens again."],
              ["Needs attention (users see \"Not available\")","The login has expired or collection has a problem."],
              ["Paused","Collection is paused."]
            ]],
            ["p", "An account with a problem shows the reason."],
            ["term", [
              ["Login needed","Not logged in yet. Collection starts after the login."],
              ["Login expired","It has to be logged in again."],
              ["Not collecting","No new usage has arrived for a while."],
              ["Error","Collection failed with an error."],
              ["Checks limited","The service blocks checks for a short time. This clears by itself soon."],
              ["Checking usage","Waiting for the first usage after a login."]
            ]],
            ["p", "Even with a problem, the last good values stay on the page, marked \"Last known value\". The page also says who has to act, for example \"An admin has to connect it again\"."]
          ]
        },
        {
          id: "summary",
          title: "Summary cards",
          blocks: [
            ["term", [
              ["Usable now","The number of accounts ready to use."],
              ["In use by me","Accounts you have marked as in use."],
              ["In use by others","Accounts other people are using, and how many people."],
              ["Next reset","The account that opens first and the time left."],
              ["Needs a look","Accounts with an expired login or a collection error. Press the number to go to them."]
            ]]
          ]
        }
      ]
    },
    {
      id: "views",
      title: "List, cards and monitor mode",
      blocks: [
        ["p", "Use the view buttons above the list to choose \"List\", \"Cards\" or \"Monitor\". The browser remembers your choice."],
        ["ul", [
          "\"List\": one row per account. Good for comparing many accounts.",
          "\"Cards\": one card per account.",
          "\"Monitor\": switches to monitor mode."
        ]],
        ["p", "A group with many accounts shows only part of them. Use \"Show N more\" or \"Show all\" to see more, and \"Show fewer\" to fold it again."]
      ],
      sub: [
        {
          id: "detail",
          title: "Account details",
          blocks: [
            ["p", "Press an account name or row to open its details."],
            ["ul", [
              "\"Email\", \"Account ID\", \"Plan\", \"Weekly reset\", \"5h reset\", \"Weekly pace\", \"Last checked\"",
              "A chart of the \"Last 7 days\"",
              "\"In use\": who is on it, since when and until when",
              "\"Why you see it\": the reason the account is visible to you (a group, direct access, or its owner shows it to you)"
            ]],
            ["note", "Accounts that another person shows to you do not show the email address."]
          ]
        },
        {
          id: "monitor-mode",
          title: "Monitor mode",
          blocks: [
            ["img", "ask", "On a touch screen, tapping a tile opens this question. The mark is set only after \"Start using\"."],
            ["p", "Monitor mode shows all accounts on one screen, without scrolling. It suits a wall display or a large screen. Email addresses are not shown."],
            ["ol", [
              "Press \"Monitor mode\" in the top bar, or \"Monitor\" in the view buttons.",
              "Accounts are split into \"Usable now\", \"Waiting for reset\" and \"Other accounts\".",
              "To leave, press Esc or the \"Exit\" button that appears when you move the mouse."
            ]],
            ["ul", [
              "When there are so many accounts that the text gets too small, the screen turns pages every 15 seconds.",
              "Pick the size with \"Small / Auto / Large\", which appears when the mouse moves or the screen is tapped. \"Auto\" follows the zoom of the system and the browser and keeps the text readable; \"Small\" puts every account on one screen. The choice is kept in that browser.",
              "Admins set the most tiles in one row for \"Auto\" under \"Settings > Monitor screen\" (default 10; 0 fits the screen). A narrow screen puts fewer in a row so the text stays readable.",
              "Monitor mode installs as an app. With monitor mode or a monitor link open, pick \"Install app\" (Chrome, Edge) or \"Add to Home Screen\" (iPhone, iPad, Android) in the browser menu: it then opens full screen, without an address bar. Monitor mode itself is full screen and hides the address bar, so its row of buttons has \"Install app\" too (Chrome and Edge show the install prompt; on iPhone and iPad it explains the steps). An app installed from a monitor link opens the monitor link this browser opened last. A full install needs an HTTPS address; on plain http, use \"Install page as app\" or \"Add to Home Screen\" for a shortcut.",
              "The buttons that appear when you move the mouse let you pick one provider.",
              "If a hidden account needs attention, a note at the top says so.",
              "With a mouse, point at a tile to see \"Start using\", \"Extend\" and \"Stop\". Moving to them with the keyboard shows them too.",
              "On a touch screen the tiles have no buttons. Tap a tile and it asks a short question such as \"Start using …?\"; confirm and the mark shows at once. For an account you are using you can pick \"Extend\" or \"Stop\"; for one waiting for its reset, \"Notify when open\". \"Show details\" opens the account's details."
            ]],
            ["note", "A monitor link made by an admin opens without signing in. On such a screen, press \"Sign in to mark with your name\" and sign in to mark accounts with your name. This sign-in ends after 8 hours, or after 30 minutes without a change to a mark."],
            ["note", "Help is not shown in monitor mode."]
          ]
        }
      ]
    },
    {
      id: "find",
      title: "Search, filters and sort",
      blocks: [
        ["ul", [
          "Search: type an account name, email or plan into the search box.",
          "Type: choose \"All\", \"Team\", \"Mine\" or \"Shown to me\". This appears only when you see more than one type of account.",
          "Provider: choose \"All\", Claude or Codex.",
          "Sort: the default is \"usable first\". Press the \"Sort:\" button and add keys under \"Add a sort key\". Press a key again to flip its direction; \"Default order\" goes back to the start."
        ]],
        ["p", "Sort keys are \"Provider\", \"Account name\", \"5h used\", \"5h reset time\", \"Weekly used\", \"Weekly reset time\", \"Per-model weekly\" and \"Status\". In the list view you can also press a column heading."],
        ["p", "If nothing matches, \"No matching accounts\" appears. Press \"Clear search\" to see all accounts again."]
      ]
    },
    {
      id: "in-use",
      title: "The \"in use\" mark",
      blocks: [
        ["img", "inuse", "Three kinds of in-use mark. (1) Yours: a blue chip with the time left (2) Somebody else's: a grey chip with the name (3) Set by that person's computer: marked \"auto\""],
        ["p", "When you work with a team account, switch on \"In use\" so that your team sees who is working on which account. The mark only informs; it locks nothing."],
        ["ul", [
          "Your mark is a blue chip with \"Me\", \"In use\" and the time left.",
          "Other people's marks are a grey chip with their initials and names."
        ]]
      ],
      sub: [
        {
          id: "in-use-buttons",
          title: "Buttons",
          blocks: [
            ["term", [
              ["Start using","Switches your mark on. It is the same button when someone else is using the account; your mark is shown next to theirs."],
              ["Extend","Moves the end time of your mark later. It cannot be pressed once the longest time is reached."],
              ["Stop","Switches your mark off. In an opened account it is also shown beside other people's marks; there it works only for people allowed to clear marks."]
            ]],
            ["p", "The buttons are in the list, on cards, in an opened account and in monitor mode. Accounts where the mark is switched off have no buttons."]
          ]
        },
        {
          id: "in-use-time",
          title: "How long a mark lasts",
          blocks: [
            ["ul", [
              "A mark switches off by itself after a set time. The default is 3 hours.",
              "Each \"Extend\" adds a set time (default 3 hours).",
              "From switching on, with extensions, a mark cannot pass the longest time (default 12 hours). After it ends you can switch it on again."
            ]],
            ["note", "Admins can change these times, and an account can have its own. An opened account tells you its time before you switch the mark on."]
          ]
        },
        {
          id: "in-use-auto",
          title: "\"auto\" marks",
          blocks: [
            ["p", "A chip with \"auto\" was set by that person's computer (for example \"in use by me · auto\"). To set this up on your computer, see \"Automatic in-use\"."],
            ["see", "auto-inuse", "Automatic in-use"]
          ]
        }
      ]
    },
    {
      id: "watch",
      title: "Notify when open",
      blocks: [
        ["img", "watch", "(1) Before: \"Notify when open\" (2) After: \"Notice set · Cancel\". Press it again to cancel."],
        ["p", "Get one notice when an account that is used up opens again."],
        ["ol", [
          "On an account under \"Waiting for reset\", press \"Notify when open\".",
          "The button changes to \"Notice set · Cancel\".",
          "When the account opens again, an \"is open again\" notice appears under the bell. If mail is set up, you also get a mail."
        ]],
        ["ul", [
          "To cancel, press \"Notice set · Cancel\" once more.",
          "One person can set up to 20.",
          "An account that can be used now cannot be watched."
        ]]
      ]
    },
    {
      id: "own-accounts",
      title: "My accounts",
      blocks: [
        ["p", "Add your own Claude or Codex account to see its usage beside the team accounts. Your accounts show their names in blue, and only you and the admins see them."],
        ["warn", "The login is stored on this server. Whoever runs the server could technically reach it. Read \"Before you add an account\" in the dialog."],
        ["p", "Admins decide how many accounts one person may add (default 10). Deleted accounts count until their saved login has been removed."]
      ],
      sub: [
        {
          id: "own-add",
          title: "Adding",
          blocks: [
            ["ol", [
              "Press \"My accounts\" in the top bar.",
              "Press \"Add my account\".",
              "Under \"Service\", choose Claude, Codex, OpenRouter or LiteLLM. LiteLLM appears after an admin has set its address.",
              "Under \"Names\", type one account name per line. A name can have up to 64 characters.",
              "Check the preview and press \"Add N\".",
              "Press \"Log in now\", or \"Later\" to do it afterwards."
            ]],
            ["note", "Until it is logged in, the account shows \"Login needed\". Each account has to be logged in once before its usage appears."]
          ]
        },
        {
          id: "own-login",
          title: "Logging in",
          blocks: [
            ["p", "aiscouter logs in through the service's official program. You never type your service password into aiscouter."],
            ["ol", [
              "Press \"Log in\" on the account (\"Log in again\" if it has expired).",
              "Press \"Open the login page\" to open the service's login page.",
              "Approve the account on the service's page.",
              "Claude: copy the code the service shows, paste it into \"Login code\" and press \"Send\".",
              "Codex: copy the code shown in the dialog with \"Copy code\" and enter it on the service's page.",
              "\"Logged in. Checking usage now.\" means you are done. The usage appears a few seconds later."
            ]],
            ["ul", [
              "Logging in several accounts? Use a separate private window for each. One window reuses the account that signed in first.",
              "Users log in one account at a time.",
              "\"Hide\" keeps the login running. To stop it, press \"Cancel login\".",
              "If a link does not go to an official login address, the open button is hidden and a warning appears. Tell an admin."
            ]],
            ["p", "OpenRouter and LiteLLM need no login: press \"Enter key\" and paste the API key. It cannot be shown again. For LiteLLM use a virtual key, not the master key."]
          ]
        },
        {
          id: "own-manage",
          title: "Rename, pause, delete",
          blocks: [
            ["term", [
              ["Rename","Changes the account name."],
              ["Pause","Stops collection for this account only. The login and the history stay. \"Resume\" starts it again."],
              ["Delete","Removes the account and its saved login. \"Keep the usage history\" leaves it in the week in review, marked as deleted; \"Delete the usage history too\" removes the history as well. This cannot be undone."]
            ]]
          ]
        },
        {
          id: "own-share",
          title: "Showing the state",
          blocks: [
            ["img", "share", "The \"Show to others\" dialog. Choose who sees the account. With \"Chosen groups\", tick at least one group."],
            ["p", "You can show the usage of your own account to others. Others see the usage only, never the login. Nobody else can change the account or log it in."],
            ["ol", [
              "In \"My accounts\", press \"Show to others\" on the account.",
              "Choose \"Only me\", \"Chosen groups\" or \"Everybody\". \"Chosen groups\" needs at least one group.",
              "Save. To change it later, press \"Change who sees it\"."
            ]],
            ["ul", [
              "The people you choose see its name, plan, usage, resets and history. They do not see the email address.",
              "Accounts you show to others can use the in-use mark too. You and the admins can clear anybody's mark.",
              "When you leave a group, it no longer sees the account.",
              "\"Everybody\" means everybody who signs in. Monitor links do not show it. If an admin has switched this off, you cannot choose it.",
              "Notices still go to you only."
            ]]
          ]
        }
      ]
    },
    {
      id: "notices",
      title: "Notifications",
      blocks: [
        ["p", "Notifications appear under the bell in the top bar. The bell shows how many are unread."]
      ],
      sub: [
        {
          id: "bell",
          title: "The bell",
          blocks: [
            ["term", [
              ["Needs action","A problem someone has to fix, such as a login to renew or collection that stopped. When it is solved, a \"Recovered\" notice follows."],
              ["Limits","Use reached a threshold, a limit was used up, or a limit reset."],
              ["Accounts","News about your own accounts, for example when an admin changed an account's type."],
              ["Open again","An account you set \"Notify when open\" for has opened again."]
            ]],
            ["p", "\"Mark all read\" marks everything as read, and \"Show older notifications\" loads earlier ones. \"My notice settings\" opens the settings."]
          ]
        },
        {
          id: "my-notices",
          title: "My notice settings",
          blocks: [
            ["p", "Open \"My notices\" in your name menu. Changes apply right away."],
            ["ul", [
              "Notices for the accounts you added: what to report, from when, and where to send it. \"Different for one account\" sets one account apart.",
              "Sent to: choose \"On the page\", \"Mail\" and any Google Chat, Slack or Microsoft Teams channels you added. Mail can be chosen only after an admin has set up a mail server.",
              "\"Get notices in a chat\": add up to 3 webhooks of Google Chat, Slack or Microsoft Teams, then choose them under \"Sent to\".",
              "\"Notices about team accounts\": an admin decides who gets these. If you get them, \"Also by mail\" turns the mail copy on or off."
            ]],
            ["note", "You only get notices about accounts you can see. Paused accounts and accounts that were never logged in are not reported."]
          ]
        }
      ]
    },
    {
      id: "auto-inuse",
      title: "Automatic in-use",
      blocks: [
        ["p", "Let Claude Code or Codex on your computer tell aiscouter which account it uses. While you work, your in-use mark then comes on by itself, marked \"auto\"."],
        ["p", "Nothing keeps running in the background. When Claude Code gets a prompt or Codex finishes a turn, a short script reports once and exits. Set it up under \"Automatic in-use\" in your name menu."]
      ],
      sub: [
        {
          id: "auto-token",
          title: "Making a personal token",
          blocks: [
            ["ol", [
              "Open \"Automatic in-use\" from your name menu.",
              "Type a \"Token name\" (for example \"My computer\") and your password under \"Password (to confirm)\".",
              "Press \"Make a token\".",
              "The token is shown now and never again. Paste it when the setup command in the next step asks for it."
            ]],
            ["ul", [
              "One person can have 5 tokens.",
              "Tokens do not expire.",
              "A session signed in on a wall screen cannot make tokens. Sign in on your own device."
            ]]
          ]
        },
        {
          id: "auto-hook",
          title: "Setting up your computer",
          blocks: [
            ["img", "auto", "\"Set up your computer\". Choosing the system changes the commands. Use \"Copy\" next to each box, then press \"Test\"."],
            ["p", "Under \"Set up your computer\", choose Windows, macOS or Linux as \"System\" to see the matching commands. Each box has a \"Copy\" button."],
            ["ol", [
              "Run command 1 once: in PowerShell on Windows, in a terminal on macOS and Linux. It downloads the script, checks its hash (and installs nothing if it does not match), asks for the token and writes a settings file only you can read. If a token is set up already, it asks whether to keep it. The token stays out of the screen and the shell history.",
              "When it asks \"add the aiscouter hooks to the Claude Code and Codex settings?\", press Enter or Y. It backs up each file (settings.json.bak-aiscouter, config.toml.bak-aiscouter) and adds only the aiscouter entries. Other hooks and settings stay as they are. On Windows the Codex line gets your own path.",
              "Restart Claude Code and Codex. Ask one of them something, then press \"Test\". It shows when and from which program the last report came."
            ]],
            ["ul", [
              "When Codex has hooks, command 1 adds them to hooks.json and uses no notify line. It takes out an aiscouter notify line from an earlier setup and puts back the line that was there before. Then trust the aiscouter hooks in /hooks in Codex (in the Codex app: Settings > Hooks); Codex runs them only after that.",
              "If a Codex without hooks has a notify line of another program (for example the computer-use helper of the Codex app), it asks whether to keep running that program. With Enter or Y, aiscouter reports first and then runs that program as before. Uninstall puts the old line back.",
              "If reports from Codex stop after an update of the Codex app, run command 1 again: the update can write its own notify line again.",
              "If it cannot add an entry safely (the settings file is not valid JSON, the hooks have another form, or the notify line of another program has a form it cannot read safely), it changes nothing and shows what to add. On Windows it also copies the Codex line to the clipboard.",
              "If you answered N or want to do it yourself, open \"Add them yourself\" and copy the hooks for Claude Code and the notify line for Codex.",
              "When a new script comes out, the token list says \"A new script is out\". Run command 1 again. You can keep your token and settings, and hooks that are there already are not added twice.",
              "Windows: no admin rights are needed. It runs without opening a window.",
              "macOS and Linux: sh and curl are needed."
            ]],
            ["warn", "If the page is not on https, it says \"This page is not on https\". Then run the setup only on a network you trust."]
          ]
        },
        {
          id: "auto-plugin",
          title: "Claude Code plugin",
          blocks: [
            ["p", "In Claude Code you can also install the hooks and MCP as one plugin. Type the two commands of the \"Claude Code plugin\" box in Claude Code, one after the other."],
            ["ul", [
              "The install asks for the hub address (without a / at the end) and your personal token. The token is kept in Claude Code's credential store.",
              "With the plugin, command 1 does not need to change the Claude Code settings; with both, each prompt is reported twice. To set up only Codex, first run export AISCOUTER_WIRE=codex in the terminal (in PowerShell: $env:AISCOUTER_WIRE = 'codex'), then command 1.",
              "Codex has no plugin; set it up with command 1.",
              "On Windows the plugin needs Git Bash."
            ]]
          ]
        },
        {
          id: "auto-remove",
          title: "Uninstalling",
          blocks: [
            ["p", "The command in the \"Uninstall\" box takes only the aiscouter entries out of the Claude Code and Codex settings (and keeps backups), and deletes the script and the settings file. On Windows it also deletes the environment variable AISCOUTER_TOKEN. Then revoke the token in the \"Personal tokens\" list and restart Claude Code and Codex. Remove the plugin in Claude Code with /plugin."]
          ]
        },
        {
          id: "auto-behavior",
          title: "How the mark comes and goes",
          blocks: [
            ["ul", [
              "When you send Claude Code a prompt, the mark comes on as \"working\" and stays while Claude Code works, however long that takes. When the work is done, it shows \"work done\" and ends a set time (default 30 minutes) later. A new prompt turns it on again.",
              "If you stop the work with Esc, no end of the work is reported. The mark then stays as \"working\" until your next prompt, the end of the session, or the longest time.",
              "Codex with hooks works like Claude Code: a prompt turns the mark on, the end of a turn or Esc shows \"work done\", and the end of the session ends it. Codex without hooks reports only when it finishes a turn, so its mark ends the set time after that.",
              "Even while working, the mark ends after the longest time (default 12 hours). It comes back only after you set it by hand or the reports pause for a while.",
              "When a Claude Code session ends, the automatic mark of that session ends. If you sign in with another account in the same session, the mark moves to the new account. While another session of yours uses the same account, the mark stays.",
              "Your own account that you keep to yourself gets no mark. Show it to a group or everyone to have it marked.",
              "A mark you set by hand always wins. Reports never shorten it or turn it into an automatic one.",
              "Reports about accounts you cannot see, or that aiscouter does not know, have no effect."
            ]]
          ]
        },
        {
          id: "auto-mcp",
          title: "Ask and mark through MCP",
          blocks: [
            ["p", "\"Ask and mark through MCP\" in the \"Automatic in-use\" dialog has the setup for Claude Code and Codex. Once connected, the assistant can:"],
            ["ul", [
              "tell the 5-hour and weekly use, reset times, state and users of the accounts you can see, optionally only those ready to use;",
              "switch your own in-use mark on and off, with the same limits as on the page."
            ]],
            ["p", "The token is read from the environment variable AISCOUTER_TOKEN, so it is not stored in the MCP configuration. On macOS and Linux, put the export line that command 1 prints into your shell profile. On Windows, command 1 sets the variable; open a new terminal. Type the commands with the single quotes as shown."]
          ]
        },
        {
          id: "auto-privacy",
          title: "What the script reads, and what it never reads",
          blocks: [
            ["ul", [
              "Claude Code: only the account's email address and organization id.",
              "Codex: only the ChatGPT account id.",
              "It sends these with the service, the program name and, for Claude Code, the fact that a session ended.",
              "It never reads or sends a login token."
            ]],
            ["p", "A personal token can only see the accounts you see and change your own in-use marks. It does not work for any other page or feature."]
          ]
        },
        {
          id: "auto-revoke",
          title: "Revoking tokens",
          blocks: [
            ["ul", [
              "The \"Personal tokens\" list shows when each token was made, last used and last reported, and the version of the script that reported last.",
              "It also says what came of the last report (for example \"turned the in-use mark on for research\"). If it says no account was found, compare the account's address in aiscouter with the address Claude Code is signed in with (/status).",
              "Press \"Revoke\" for tokens you no longer use. Computers using that token can no longer report.",
              "Changing or resetting your password revokes all tokens. Suspending or deleting a user removes them too.",
              "Admins can see and revoke your tokens as well."
            ]]
          ]
        }
      ]
    },
    {
      id: "account-security",
      title: "Password and signed-in devices",
      blocks: [
        ["p", "Changing the password"],
        ["ol", [
          "Press \"Change password\" in your name menu.",
          "Enter the \"Current password\", the \"New password\" and \"New password again\". The new password needs at least 10 characters.",
          "After saving, your other devices are signed out and all your personal tokens are revoked."
        ]],
        ["p", "Signed-in devices"],
        ["ul", [
          "\"Signed-in devices\" in your name menu lists the browsers that are signed in, their address and when they were last used.",
          "Any device other than \"This device\" can be ended with \"Sign out\".",
          "If you do not know a device, sign it out and change your password."
        ]]
      ]
    },
    {
      id: "small-screens",
      title: "Small screens",
      blocks: [
        ["p", "In a narrow window or on a phone the page gets simpler. What is left out moves elsewhere."],
        ["p", "Narrower than 1200 pixels"],
        ["ul", [
          "\"Monitor mode\", refresh, language and theme move into your name menu. The question-mark button opens this help.",
          "Type, provider and sort move into one \"Filter & sort\" button, which shows how many conditions are on. Sorting offers \"Usable first\", \"By name\" and \"Soonest reset\".",
          "The list shrinks to four columns: \"Account\", \"Weekly limit\", \"Reset\" and \"In use\". The 5-hour bar is shown small under the weekly bar.",
          "\"Monitor\" leaves the view buttons. Open monitor mode from your name menu.",
          "The \"In use by others\" summary card is left out; its number is shown on the \"In use by me\" card. The right column moves below the list, without \"Opening soon\".",
          "\"Waiting for reset\" and \"Needs attention\" become one-line lists. In the cards view the accounts show as blocks in two columns."
        ]],
        ["p", "Narrower than 600 pixels (phones)"],
        ["ul", [
          "The menu moves to a row of tabs under the top bar. Only the update time is shown beside the title.",
          "Each account is one block. Names wrap instead of being cut. Tap an account to open its details full screen. The in-use buttons, \"Notify when open\" and the login button are there too.",
          "The \"List\" and \"Cards\" switch and the right column, such as use by hour, are not shown.",
          "Rows under \"Waiting for reset\" leave out the in-use chips. Tap the bell icon to set \"Notify when open\".",
          "Rows under \"Needs attention\" have \"Log in again\" right there.",
          "\"Week in review\" is folded. Press \"Show details\" to open it."
        ]]
      ]
    },
    {
      id: "user-faq",
      title: "Questions and troubleshooting",
      blocks: [
        ["term", [
          ["\"Login expired\" or \"Login needed\"","For your own account, press \"Log in again\" or \"Log in\". For a team account the page says who has to act, for example \"An admin has to connect it again\". Tell that person."],
          ["\"Not collecting\" or \"Error\"","The collector on the server may have a problem. Tell an admin. Meanwhile the last good values are shown."],
          ["\"Checks limited\"","The service blocks checks for a short time. This clears by itself soon."],
          ["\"Access from this address is not allowed.\"","An admin has limited the addresses that may connect, and yours is not in the list. Connect from an allowed network or ask an admin."],
          ["\"Can't reach the hub\"","Check your network connection. The page updates by itself once it is back."],
          ["An account I expect is missing","First clear the search and the filters. If it is still missing, you may not have access. Admins open team accounts through groups or direct access. An account shown to you disappears when its owner stops showing it, when you leave the group it was shown to, or when the owner is suspended."],
          ["I forgot my password","Ask an admin for a password reset link."],
          ["\"This user is suspended\"","An admin has suspended you. Contact an admin."]
        ]]
      ]
    }
  ],
  manager: [
    {
      id: "mgr-role",
      title: "What a group manager can do",
      blocks: [
        ["p", "A group manager is a user an admin has chosen among the members of a group. In addition to everything in the user manual, a manager can do the following, for their own groups only."],
        ["ul", [
          "Add, log in, rename, pause and delete the group's team accounts.",
          "Set the notices for the group's team accounts.",
          "Clear anybody's in-use mark on the group's team accounts.",
          "Add people who have joined to the group, and remove members.",
          "Invite new people to the group as users.",
          "Read the history of changes about the group."
        ]],
        ["p", "What a group manager cannot do"],
        ["ul", [
          "Change roles or invite admins. An invite always makes a user.",
          "See or change other groups and their accounts.",
          "Allow an account for another group, make it someone's account, or move it to the whole installation. Admins do that.",
          "Remove another group manager from the group. Only admins choose and remove managers.",
          "Change settings of the whole installation.",
          "See members' email addresses or when they were last seen."
        ]],
        ["see", "start", "User manual"]
      ]
    },
    {
      id: "mgr-page",
      title: "The group management page",
      blocks: [
        ["p", "Press \"Manage group\" in the top bar; your name menu has the same item. \"Usage page\" takes you back to the usage page."],
        ["term", [
          ["Accounts","The group's team accounts."],
          ["People","Members and invites."],
          ["Plan use","How much the subscriptions the group sees are used, week by week."],
          ["Notifications","Notices for the group's team accounts."],
          ["History","Changes about this group."]
        ]],
        ["p", "If you manage several groups, pick one under \"Group\"."],
        ["note", "If an admin removes you as a manager, \"You no longer manage a group, so the usage page is shown again.\" appears."]
      ]
    },
    {
      id: "mgr-accounts",
      title: "Group accounts",
      blocks: [
        ["p", "Every member of the group sees its team accounts. Admins can allow other groups or people too. The list labels them \"<group name> group\" instead of \"Team\"."],
        ["ol", [
          "On the \"Accounts\" tab, press \"Add team accounts of the group\".",
          "Choose the service, type one name per line and add them.",
          "Press \"Log in now\". Logging in works as in the user manual, one account at a time."
        ]],
        ["see", "own-login", "How to log in an account"],
        ["p", "Press an account row to open it."],
        ["ul", [
          "\"In use\": who is on it and until when. \"Stop\" clears anybody's mark.",
          "\"Notices\": give this account its own notices, or none. \"Use the default\" follows the group's settings.",
          "Buttons: \"Log in\" (when a login is needed), \"Rename\", \"Pause\" or \"Resume\", and \"Delete\"."
        ]],
        ["p", "When deleting, choose \"Keep the usage history\" or \"Delete the usage history too\". With the history kept, it stays in the week in review, marked as deleted. The saved login is removed either way."],
        ["note", "Admins set how many accounts one group can have (default 50). Deletions that are not finished count. At the limit, the add button cannot be pressed."],
        ["note", "The accounts stay with the group when you stop being a manager or leave the group."]
      ]
    },
    {
      id: "mgr-people",
      title: "Group members",
      blocks: [
        ["p", "Members see every team account of the group. Manage them on the \"People\" tab."],
        ["ul", [
          "Add: under \"Add somebody who has joined\", pick someone with \"Choose a person\" and press \"Add\". Of people outside the group you see only the name. If nobody is left, invite new people instead.",
          "Remove: press \"Remove from group\" and confirm. They no longer see the team accounts they saw only through this group.",
          "Managers are marked \"Manager\" and show \"Only admins can remove a manager\"."
        ]],
        ["p", "If you manage several groups, tick the groups to add the person to. All are ticked at first; groups the person is in already are not listed."]
      ]
    },
    {
      id: "mgr-invites",
      title: "Invites",
      blocks: [
        ["img", "invite", "The invite dialog of a manager of several groups. Choose at least one of the \"Groups to join\"."],
        ["ol", [
          "On the \"People\" tab, press \"Invite\".",
          "Enter the new person's email.",
          "If you manage several groups, choose the \"Groups to join\" (at least one). With one group, the dialog only says which group it is.",
          "Press \"Create link\".",
          "Copy it with \"Copy link\" and pass it on yourself. If an admin has set up a mail server, \"Send by mail\" works too."
        ]],
        ["ul", [
          "The new person always joins as a user, in the chosen groups.",
          "The link is shown only when it is made. It works once and for 7 days.",
          "Sending by mail makes a new link, so a link you copied before stops working.",
          "\"Invites not used yet\" shows each invite's groups and days left. \"New link\" replaces the earlier link; \"Cancel invite\" ends the invite.",
          "When the person joins, groups you no longer manage are dropped. If none are left, the invite has expired."
        ]],
        ["note", "If the email has joined or been invited already, you see \"An invite cannot be created for this address.\" Only admins see the exact reason."],
        ["note", "Too many changes in a short time give \"Too many changes in a short time. Try again later.\""]
      ]
    },
    {
      id: "mgr-report",
      title: "Plan use",
      blocks: [
        ["p", "The \"Plan use\" tab shows how much the subscriptions the group sees were used in the last 4, 8 or 12 weeks. Only finished weeks count."],
        ["p", "Below 40% on average is \"Room to spare\"; 90% or more, or a limit that was reached, is \"Too little\"; anything in between is \"About right\". With fewer than 2 weeks of records it is \"Too early to say\"."],
        ["p", "Monthly prices are entered by admins. \"Download CSV\" saves the tables as a file."]
      ]
    },
    {
      id: "mgr-notices",
      title: "Group notices",
      blocks: [
        ["p", "Set the notices for the group's team accounts on the \"Notifications\" tab. The form is the same as the admins' form for team accounts. Changes apply right away."],
        ["ul", [
          "Needs action: someone has to log in again, no new usage arrives, or Claude or Codex returns errors.",
          "Limits: weekly, 5-hour or per-model use reaches a threshold.",
          "Sent to: \"All members of <group name>\", chosen members, and the channels admins allowed for this group.",
          "\"Channels you can use\" lists the allowed channels. If there are none, ask an admin."
        ]],
        ["see", "adm-notices", "Notice options in detail"]
      ]
    },
    {
      id: "mgr-history",
      title: "History",
      blocks: [
        ["p", "The \"History\" tab shows only changes about this group: members added and removed, invites, accounts added and deleted, renames, pauses and notice changes. Use \"Search by person or text\" to find entries."]
      ]
    }
  ],
  admin: [
    {
      id: "adm-overview",
      title: "The admin console",
      blocks: [
        ["p", "Admins manage users, groups, team accounts, monitor links, notifications and settings. Press \"Admin\" in the top bar to open the console; \"Usage page\" takes you back."],
        ["term", [
          ["Users","Invite people and set their role, groups and access."],
          ["Groups","Create groups and set their members, managers and team accounts."],
          ["Team accounts","The installation's and the groups' team accounts."],
          ["User accounts","Accounts people added themselves."],
          ["Plan use","Find subscriptions that are hardly used or too small, and compare groups."],
          ["Monitor links","Read-only screens that need no sign-in."],
          ["Notifications","Notices for team accounts and where they go."],
          ["Settings","Installation-wide settings such as in-use times, limits, access, language and the mail server."],
          ["History","Sign-ins and changes."]
        ]],
        ["p", "Admins use every feature of the user manual too, and see all team accounts and all user accounts. There is always at least one admin."],
        ["see", "start", "User manual"],
        ["note", "In a narrow window, the admin menu and the settings sections become one row that scrolls sideways."]
      ]
    },
    {
      id: "adm-people",
      title: "Users",
      blocks: [
        ["p", "\"Users\" lists people. The numbers at the top are all users, admins, group managers and pending invites. Filter with \"All\", \"Admins\" and \"Group managers\", and use \"Search by name or email\"."]
      ],
      sub: [
        {
          id: "adm-invite",
          title: "Invites",
          blocks: [
            ["ol", [
              "Press \"Invite\".",
              "Enter the \"Email\" and choose \"User\" or \"Admin\" as \"Role\".",
              "For a user, choose the groups to join. Admins see all accounts, so they need no groups.",
              "Press \"Create link\".",
              "Pass it on with \"Copy link\", or press \"Send by mail\" if a mail server is set up."
            ]],
            ["ul", [
              "An invite link works once and for 7 days. It is shown only when it is made; the server keeps only a hash.",
              "Under \"Invites not used yet\", \"New link\" replaces a link and \"Cancel invite\" ends it. \"Show invite links\" jumps to this list.",
              "Invites made by an admin who was demoted, suspended or deleted stop working."
            ]]
          ]
        },
        {
          id: "adm-user-detail",
          title: "Roles, suspension, deletion, resets",
          blocks: [
            ["p", "Press a user's name to open the details."],
            ["term", [
              ["Role","Switch between \"User\" and \"Admin\". You cannot change your own role, and the last admin cannot become a user."],
              ["Suspend","Signs them out right away and stops collection for the accounts they added. The accounts and saved logins stay. \"Lift suspension\" undoes it. Personal tokens are removed and do not come back."],
              ["Delete","Removes the person together with the accounts they added and their saved logins. This cannot be undone."],
              ["Password reset link","Makes a link that works once and for 24 hours. Changing the password with it signs out other devices and revokes all personal tokens."],
              ["Groups","Tick boxes to add or remove the person. Members of a group see its team accounts."],
              ["Manager of a group","Choose which of the person's groups they manage."],
              ["Team accounts this person can see","The accounts and why. \"Pick an account to allow outside the groups\" gives direct access; \"Remove access\" takes direct access back."],
              ["Accounts this person added","Their own accounts and their state."],
              ["Personal tokens","See and \"Revoke\" the person's tokens."]
            ]],
            ["note", "You cannot suspend or delete yourself. Ask another admin."]
          ]
        },
        {
          id: "adm-preview",
          title: "View as this user",
          blocks: [
            ["p", "\"View as this user\" shows exactly what that person sees. It is view only; nothing can be changed. \"Back to admin\" returns."]
          ]
        }
      ]
    },
    {
      id: "adm-groups",
      title: "Groups and group managers",
      blocks: [
        ["p", "People in a group see all of its team accounts. Changes apply right away."],
        ["ol", [
          "Press \"Create group\", type the \"Name of the new group\" and press \"Create\".",
          "Add people with \"Add people\"; remove them with \"Remove\".",
          "Use the \"Manager\" switch beside a member to make them a group manager.",
          "Under \"Team accounts it can see\", tick the team accounts the group sees. \"Select all\" and \"Clear all\" are there too."
        ]],
        ["ul", [
          "Managers manage the group's team accounts, people and notices. They must be members; admins manage every group already.",
          "\"Rename\" changes the group name.",
          "\"Delete group\" keeps the people and accounts. Team accounts that someone saw only through this group disappear for them.",
          "A group that still has its own team accounts cannot be deleted. Move them with \"Change type\" or delete them first."
        ]],
        ["see", "mgr-role", "What a group manager can do"]
      ]
    },
    {
      id: "adm-shared",
      title: "Team accounts",
      blocks: [
        ["p", "Accounts added by admins. Only the people you allow see them; admins always do. The numbers at the top are team accounts, in use now, weekly used up and collection errors."],
        ["p", "Filter with \"Search by account name\", the group filter and the state filter (\"Any state\", \"In use\", \"Full\")."]
      ],
      sub: [
        {
          id: "adm-shared-add",
          title: "Adding and logging in",
          blocks: [
            ["ol", [
              "Press \"Add team accounts\".",
              "Choose the \"Service\" and type one name per line under \"Names\". At most 200 at once.",
              "Choose the \"Groups that can see them\". With none, only admins see them.",
              "Press \"Add N\", then \"Log in now\"."
            ]],
            ["p", "Admins can log in several accounts one after another. \"Leave the other N for later\" stops the logins that are still waiting. Logging in works as in the user manual."],
            ["see", "own-login", "How to log in an account"]
          ]
        },
        {
          id: "adm-shared-access",
          title: "Who can see it",
          blocks: [
            ["p", "Press an account row to open it."],
            ["term", [
              ["Who can see it","Everyone who sees the account now, and why."],
              ["Allowed groups","All members of the ticked groups see it."],
              ["Allow one person directly","Give one person access with \"Pick a person\"; take it back with \"Remove access\"."],
              ["\"In use\" mark","\"Use the mark on this account\" switches it on or off. Turn off \"Use the default\" to give the account its own times. \"Stop\" clears the mark of someone using it."],
              ["Notices","Give this account its own notices, or none."]
            ]],
            ["p", "The opened row also has \"Log in\" (when needed), \"Rename\", \"Pause\", \"Change type\" and \"Delete\"."]
          ]
        },
        {
          id: "adm-shared-bulk",
          title: "Several accounts at once",
          blocks: [
            ["p", "Tick the boxes in front of accounts to get a selection bar with \"Change type\", \"Pause all\", \"Resume all\" and \"Clear selection\"."]
          ]
        },
        {
          id: "adm-kind",
          title: "Change type",
          blocks: [
            ["p", "\"Change type\" changes whom an account belongs to. No new login is needed."],
            ["term", [
              ["Team account (everyone)","It becomes a team account of the whole installation. Only people you then allow see it; until then, only admins."],
              ["Team account of a group","It becomes a team account of the group picked under \"Choose a group\". Its members see it and its managers manage it."],
              ["A person's account","It becomes the account of the person picked under \"Pick a person\". Only that person and the admins see it."]
            ]],
            ["ul", [
              "The account id, the saved login and the history stay.",
              "Moving to or from a person's account drops groups, direct access, showing to others, in-use marks and notice settings of its own.",
              "Moving between the whole installation and a group keeps access, in-use marks and history; notices follow the settings of the new place.",
              "Changing a user's account hands over the saved login as well, and that person can no longer manage it. They are told.",
              "It is not possible while the account is being logged in, or for a suspended person or one who would be over their limit."
            ]]
          ]
        },
        {
          id: "adm-shared-delete",
          title: "Deleting",
          blocks: [
            ["p", "\"Delete\" stops the collector, cancels a running login and removes the saved login. Choose \"Keep the usage history\" or \"Delete the usage history too\"."],
            ["p", "Accounts deleted with their history kept are listed under \"History of deleted accounts\". The allowed people can still see the past weeks; \"Remove access\" ends that."],
            ["note", "If the worker is down, the deletion is recorded and finished when it is back."]
          ]
        }
      ]
    },
    {
      id: "adm-user-accounts",
      title: "User accounts",
      blocks: [
        ["p", "\"User accounts\" lists the accounts people added themselves, with the owner, 5-hour and weekly use, state and last check."],
        ["ul", [
          "Admins can \"Pause\", \"Change type\" and \"Delete\" them.",
          "Logging in and renaming is up to the owner.",
          "Accounts shown to others say to whom. \"Stop showing\" ends it; admins cannot widen it."
        ]]
      ]
    },
    {
      id: "adm-report",
      title: "Plan use",
      blocks: [
        ["p", "\"Plan use\" shows which subscriptions have room to spare and which are too small. Choose the last 4, 8 or 12 weeks. Only finished weeks count, not the current one. If the records do not go back that far, the weeks that exist are used and their number is shown."],
        ["term", [
          ["Average weekly peak","The highest use of the weekly limit in each week, averaged."],
          ["5h limit reached","How often the 5-hour limit was used up in that time."],
          ["Room to spare","Below 40% on average. This subscription may be one to give up."],
          ["Too little","90% or more on average, or a limit was reached."],
          ["About right","Anything in between."],
          ["Too early to say","Fewer than 2 weeks of records."]
        ]],
        ["p", "\"Add price\" lets you enter the monthly price and currency of an account. A price that is not entered is never guessed. With a price, \"Unused share (reference)\" appears: the monthly price times the unused percentage. It is not money you get back. Different currencies are never added up."],
        ["p", "The \"By group\" table has the group's own accounts and the team accounts allowed for it. An account several groups see counts in each of them, and once in the total. User accounts count in the total only."],
        ["p", "Accounts that are paid by use get no result; what they spent is shown separately."],
        ["p", "\"Download CSV\" saves the tables as a file."],
        ["note", "The vendors only say what percentage of a limit is used. When several people use one account, their shares cannot be told apart."],
        ["note", "Group managers see their own group under \"Manage group\", \"Plan use\". They see monthly prices but cannot change them."]
      ]
    },
    {
      id: "adm-monitor",
      title: "Monitor links",
      blocks: [
        ["p", "Links for screens nobody operates, such as a wall display. They need no sign-in."],
        ["ol", [
          "Under \"New link\", type a \"Link name\" (for example Wall screen).",
          "Choose what it shows: \"All team accounts\" or one group.",
          "Press \"Create link\".",
          "Copy the link or use \"Open in a new tab\". Open the address in the browser of the display."
        ]],
        ["ul", [
          "The link is shown only when it is made.",
          "\"New link\" replaces the earlier link. Screens opened with the earlier link stop showing usage.",
          "\"Revoke\" ends the link. Open screens then show \"This monitor link has been revoked\".",
          "Accounts people added themselves are never shown.",
          "Restoring a backup removes all monitor links."
        ]],
        ["warn", "Anyone who has a link can see the screen, including the names of people using an account. Open it only on known screens."],
        ["note", "Switch off power saving on the display and the computer. For an unattended screen, open the address in the browser's own full screen (F11 or kiosk mode)."]
      ]
    },
    {
      id: "adm-notices",
      title: "Notifications",
      blocks: [
        ["p", "\"Notifications\" sets the notices for team accounts. People set the notices for accounts they added themselves, and group managers set them for their group's team accounts. Changes apply right away."]
      ],
      sub: [
        {
          id: "adm-action-notices",
          title: "Action notices",
          blocks: [
            ["p", "Problems someone has to fix. Choose at least one."],
            ["ul", [
              "\"someone has to log in again\"",
              "\"no new usage arrives\"",
              "\"Claude or Codex returns errors\"",
              "\"no account is being collected\""
            ]],
            ["ul", [
              "\"Notify after it has lasted\": problems that pass quickly are not reported. Choose 1 to 1440 minutes (default 10).",
              "A recovery notice is sent once when it is solved.",
              "\"Remind once a day until it is solved\" is optional.",
              "When several accounts fail together, one message covers all of them.",
              "Paused accounts, accounts never logged in, and the time after an export are not reported."
            ]]
          ]
        },
        {
          id: "adm-limit-notices",
          title: "Limit notices",
          blocks: [
            ["img", "limits", "\"Limit notices\". Set the usage that starts the notices and how often they follow."],
            ["p", "Report \"Weekly\", \"5 hours\" and \"Per model\" use. At first only weekly is on."],
            ["term", [
              ["Threshold","Notices start at this use (default 95%). Choose 50 to 100."],
              ["After that: every 1%","A notice for every further percentage point."],
              ["After that: % steps","A notice every N points (2 to 50), counted from the threshold."],
              ["After that: only once","One notice at the threshold."],
              ["Tell when it resets","A notice when an account that reached the threshold resets."],
              ["Quiet hours","Between \"Start\" and \"End\", mail and chat notices are held back and sent at the end. Action notices are sent right away even then."]
            ]],
            ["p", "At 100%, a \"limit used up\" notice is sent once."]
          ]
        },
        {
          id: "adm-recipients",
          title: "Recipients",
          blocks: [
            ["ul", [
              "\"Change recipients\" picks \"All admins\", chosen people, and chat channels or webhooks.",
              "\"How people get it\" picks \"On the page\" and \"Mail\". Mail needs a mail server.",
              "People only get notices about accounts they can see.",
              "Each recipient can switch off the mail copy of team-account notices."
            ]]
          ]
        },
        {
          id: "adm-channels",
          title: "Where to send: Google Chat, Slack, Teams and webhooks",
          blocks: [
            ["p", "Add each place once under \"Where to send\"; then choose it as a recipient above."],
            ["ol", [
              "Create a webhook address in the service you use. How to do that is described below.",
              "Press \"Add a channel\", choose the \"Kind\" and enter the \"Name\" and \"Webhook address\".",
              "To let group managers use this channel, tick groups under \"Groups whose managers may send notices here\".",
              "Save, then press \"Send a test\". The outcome appears under \"Last result\"."
            ]],
            ["ul", [
              "Google Chat: Space settings, Apps & integrations, Webhooks. The address starts with https://chat.googleapis.com/v1/spaces/ and contains key and token.",
              "Slack: choose a channel under Incoming Webhooks in the settings of your Slack app. The address starts with https://hooks.slack.com/services/.",
              "Microsoft Teams: use the template \"Send webhook alerts to a channel\" in the Workflows app, and allow \"Anyone\" to call it. The host of the address ends in api.powerplatform.com or logic.azure.com. Addresses of the old connectors (webhook.office.com) do not work.",
              "\"Generic webhook\" sends JSON to any address, with the message in its text field. For private-network or http addresses, switch on \"Allow addresses in the private network (also http)\".",
              "The full webhook address cannot be shown again once saved. Enter it only to change it.",
              "If a Google Chat space does not take cards, the same content is sent as text, without icons.",
              "Failed sends are retried after 30 seconds, 2 minutes, 10 minutes, 1 hour and 3 hours."
            ]],
            ["warn", "People in a chat channel can read the names and usage of the team accounts sent there."]
          ]
        },
        {
          id: "adm-message-example",
          title: "Example message",
          blocks: [
            ["p", "\"Example message\" previews how a message looks in Google Chat. Messages contain the account name, the problem or the use, and a link. They never contain email addresses or tokens."],
            ["ul", [
              "Action notice: the account name with a problem such as \"Login expired\". When it is solved, a \"Recovered\" message is added to the same thread.",
              "Limit notice: the account name with the use, such as \"Weekly use 95%\", \"Weekly limit used up\" when it is full, and \"Weekly limit reset\" when it resets."
            ]],
            ["p", "\"Show icons in messages\" switches the service icons on or off. Google fetches the icons from a public address that contains nothing about your accounts. A link is added only when \"Address (optional)\" is set in the settings."]
          ]
        }
      ]
    },
    {
      id: "adm-settings",
      title: "Settings",
      blocks: [
        ["p", "\"Settings\" is split into sections; the section buttons at the top jump to them. Press \"Save\" in a section to apply it right away."]
      ],
      sub: [
        {
          id: "set-inuse",
          title: "\"In use\" mark",
          blocks: [
            ["term", [
              ["Switches off after","A mark ends this long after it is switched on. Default 3 hours."],
              ["One extension adds","Added each time Extend is pressed. Default 3 hours."],
              ["Longest time","From switching on, with extensions. Default 12 hours. \"No limit on the longest time\" can be switched on."],
              ["Automatic in-use lasts","Every report from somebody's computer starts it again. 5 to 240 minutes, default 30."],
              ["Automatic in-use runs at most","Ends after this even while reports keep coming. 1 to 24 hours, default 12."]
            ]],
            ["ul", [
              "The first three times are 10 minutes to 24 hours, in \"h\" or \"min\". The switch-off time and the extension cannot be longer than the longest time.",
              "A change applies from the next switch-on or extension. People already marked keep their end time.",
              "To give one account its own times, open it under \"Team accounts\" and use its \"In use\" mark settings."
            ]]
          ]
        },
        {
          id: "set-forecast",
          title: "Forecast",
          blocks: [
            ["p", "Switch \"Show when a limit runs out\" off and the expected times disappear for everybody: in the list, the cards, monitor mode and opened accounts. It is on by default. The switch works at once."]
          ]
        },
        {
          id: "set-limits",
          title: "Account limits",
          blocks: [
            ["term", [
              ["Accounts one person may add","Default 10. With 0, users cannot add accounts of their own. Accounts that exist already stay."],
              ["Team accounts one group can have","The limit for the group accounts that managers add. Default 50. Deletions that are not finished count."],
              ["Also allow showing to everybody","When on, people may show their own accounts with everybody who signs in. Switching it off hides accounts shown to everybody right away; showing to groups stays."]
            ]]
          ]
        },
        {
          id: "set-access",
          title: "Access and security",
          blocks: [
            ["p", "Allowed addresses"],
            ["p", "From which addresses this page can be reached. From any other address not even the sign-in page opens. Empty means from everywhere."],
            ["ul", [
              "One per line: an address (for example 192.0.2.5) or a network (for example 192.0.2.0/24, 198.51.100.0/24, 2001:db8::/32), with a note after # if you like.",
              "0.0.0.0 lets everybody in. The list can have up to 100 lines.",
              "\"Your address now\" is shown. If it is not in the list, press \"Add my address\".",
              "Changes apply right away to signed-in people, the page, the API and monitor links. Collectors on other computers and computers that report automatic in-use must be in the list too.",
              "\"Refused connections\" counts what was blocked since the hub started."
            ]],
            ["img", "ranges", "\"Allowed addresses\". Before saving, check that \"Your address now\" below is inside the list."],
            ["warn", "To avoid locking yourself out: a list without your current address is not saved. If nobody can get in any more, for example after a network change, run docker compose run --rm tools reset-ranges on the server. The page can then be reached from everywhere again."],
            ["note", "Ranges can be set only when addresses tell clients apart. If all connections so far came from one address, open this page on another computer or phone, then press \"Check again\". If all browsers show up with one address (Docker Desktop, NAT and so on), ranges cannot be set; follow the hint on the page to install aiscouter-front or fix the address rewriting in front."],
            ["p", "Address (optional)"],
            ["p", "The address used for links in notices and invites (for example https://scouter.example.com). Left empty, invite links use the address the admin has open, and notices carry no link."],
            ["p", "View password"],
            ["p", "Shown only on installations that had a view password from an earlier version. While it is on, anyone who knows it can see the usage of all team accounts without signing in (no email addresses). \"Switch the view password off\" ends this. First make sure those people are invited, and switch wall displays to monitor links."]
          ]
        },
        {
          id: "set-api",
          title: "API services",
          blocks: [
            ["p", "With an \"Address of LiteLLM\", LiteLLM virtual keys can be added as accounts (for example https://litellm.example.com). OpenRouter needs nothing here."],
            ["ul", [
              "A key goes only to the address it was saved with. After a change, enter the keys again.",
              "With an http address the keys travel unencrypted."
            ]]
          ]
        },
        {
          id: "set-start-notices",
          title: "Starting notices for new people",
          blocks: [
            ["p", "Accounts added by people who join from now on start with these notices. People who have already joined keep theirs. The form is the same as for team accounts."]
          ]
        },
        {
          id: "set-lang",
          title: "Language and history",
          blocks: [
            ["term", [
              ["Language of notices and mails","The language of what is sent by mail and chat: 한국어 or English. Everybody picks the language of the page themselves."],
              ["Keep the history for","Older sign-ins and changes are removed. 7 to 3650 days, default 365."]
            ]]
          ]
        },
        {
          id: "set-mail",
          title: "Mail server and icons",
          blocks: [
            ["p", "The mail server sends notice mails, invites and reset links. Any SMTP server works."],
            ["ol", [
              "Under \"Email (SMTP)\", enter the \"Server\" and the \"Port\".",
              "Choose the \"Security\". With \"None\", the password and the mails travel readable; use it only for a server in your own network.",
              "With \"Sign in to the server\", enter the \"User name\" and \"Password\". Otherwise choose \"No sign-in\".",
              "Enter the \"Sender name\" and \"From address\", then save.",
              "Check it with \"Send a test mail\"."
            ]],
            ["ul", [
              "With a new server or user name, the password has to be entered again.",
              "\"Stop using mail\" removes the saved mail server, and no more notices go out by mail.",
              "\"Show icons in Google Chat messages\" switches the icons on or off. \"Change the address of the icons\" points to another public https folder with claude-color.png and codex-color.png."
            ]]
          ]
        }
      ]
    },
    {
      id: "adm-audit",
      title: "History",
      blocks: [
        ["p", "\"History\" records sign-ins, failed sign-ins, and changes to users, access, accounts and settings. No secrets are recorded. Failed sign-ins keep only the address, never what was typed."],
        ["ul", [
          "Filter with \"All\", \"Sign-ins\", \"Access\", \"Accounts\" and \"Settings\".",
          "Find entries with \"Search by person or text\".",
          "\"Show older entries\" loads earlier ones.",
          "\"Download CSV\" saves the shown entries to a file.",
          "Entries older than the keeping time are removed. Change it under \"Keep the history for\" in the settings."
        ]]
      ]
    },
    {
      id: "adm-backup",
      title: "Backup and migration",
      blocks: [
        ["p", "Everyday backup"],
        ["ul", [
          "\"Download backup\" on the \"Team accounts\" page saves the account list, the usage history and more to a file. Nothing stops.",
          "On the server, docker compose run --rm tools export --no-credentials makes the same backup.",
          "It contains no logins, passwords or password hashes, webhook addresses or mail passwords. It is not encrypted, so names, email addresses and usage can be read by anyone who has the file.",
          "Restore it on the server with the tools import command. On a new installation every account must be logged in again, and webhook addresses and the mail password must be entered again."
        ]],
        ["p", "Moving to another computer"],
        ["ol", [
          "On the old computer, run docker compose run --rm tools export. It asks for a passphrase (at least 12 characters), stops all collectors and writes an encrypted file that includes the logins.",
          "Install on the new computer, put the file into the backup folder and run docker compose run --rm tools import <file name>.",
          "When the new computer works, remove the old installation."
        ]],
        ["warn", "One login must be used in one place only. After an export, the old computer's page says collection is paused and offers \"Resume here\". Once the new computer collects, do not resume on the old one: a login used in two places logs both out."],
        ["note", "Importing a backup returns users, roles, groups and access to that point in time. Afterwards, check who can see what. Everybody has to sign in again, and monitor links and personal tokens are gone. The allowed addresses of the current installation are kept."]
      ]
    },
    {
      id: "adm-security",
      title: "Security notes",
      blocks: [
        ["ul", [
          "Roles: admins see and change everything, except that they cannot log in other people's accounts or change users' notice settings. Group managers handle their own groups only; users handle the accounts they are allowed and their own.",
          "What the hub stores: the account list, usage history, users, groups, settings and the history of changes. Passwords, links and personal tokens are stored only as hashes. Webhook addresses and the mail password are stored as they are, because the hub has to use them, but they are never shown again.",
          "Service logins are not in the hub but only in the collection container (worker). Whoever runs the server can technically reach all saved logins and data. Tell people this before they add their own accounts.",
          "Links (invite, reset, monitor) are shown once. If one gets lost, make a new one.",
          "Personal tokens work only for automatic in-use and MCP. They read what their owner can see and change only the owner's in-use marks.",
          "http and https: everything works over http, but on http anyone who can watch the network can read passwords and sessions. When someone signs in over http, admins see \"Someone signed in over an unencrypted address (http)\" once. If people connect from outside your own network, use https.",
          "Allowed addresses add to the sign-in; they do not replace it."
        ]]
      ]
    },
    {
      id: "adm-trouble",
      title: "Troubleshooting",
      blocks: [
        ["term", [
          ["\"Login expired\"","For a team account, open it and press \"Log in\" to log in again. A user's account must be logged in again by its owner. If the same login is also used elsewhere (a copy from a desktop program, another installation), it keeps getting logged out."],
          ["\"Not collecting\", \"Error\", \"The collector does not answer\"","Check on the server that the worker container is running, and that only one runs. If \"Another collector also sends usage\" appears, remove the old agent container right away."],
          ["\"Access from this address is not allowed.\"","The address is not in the allowed addresses. If no admin can get in, run docker compose run --rm tools reset-ranges on the server."],
          ["Mail is not sent","In the mail server settings, press \"Send a test mail\" and read the reason, such as \"the user name or password was refused\", \"the certificate could not be verified\" or \"the server does not offer STARTTLS\". Check the server, port, security and sender address. A server with a certificate from an in-house authority needs that authority added to the server configuration."],
          ["Google Chat, Slack or Teams gets nothing","Press \"Send a test\" and read \"Last result\". Check in the service that the webhook or the workflow still exists and is switched on. In Teams, \"Anyone\" has to be allowed to call the workflow. After restoring a backup, the webhook address must be entered again. Also check that the channel is chosen as a recipient."],
          ["No admin can sign in","On the server, run docker compose run --rm tools reset-link <email> and open the link it prints."]
        ]],
        ["see", "user-faq", "User troubleshooting"]
      ]
    }
  ]
};
