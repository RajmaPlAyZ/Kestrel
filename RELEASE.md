# Kestrel 1.0.2 for Windows x64

## New in this build

### Agent team

Open a trusted project and select **Chat > Team**. You can use Team independently of a ChatGPT or OpenRouter chat connection. Each agent uses its own installed CLI, account and permissions.

1. Pick one lead, describe the task and choose **Run lead**. The lead can work on project files and run tests. Check your working tree first.
2. Read the lead report. Select one or more reviewers and choose **Share report for review**. Reviewers run in parallel and receive the task and lead report.
3. Inspect their findings. Choose **Send reviews to lead** for a refinement pass. Review the diff in Changes before committing.
4. Choose **New task** to clear the round. Only complete, tagged reports are relayed. Team reports stay in memory and disappear on reset, project change or exit.

**Permissions and privacy.** Team can share project data with the selected providers. The lead is instructed to leave changes uncommitted. Reviewers are instructed to avoid edits but share the same working directory. These instructions are not a sandbox.

### Agent detection and handoff

- Kestrel scans for installed CLIs on startup and every 30 seconds. Refresh to rescan and hover over an agent to inspect its path. Detection does not verify login.
- Codex uses its app server. Antigravity and OpenCode use ACP. Kiro CLI requires ACP with explicit untrusted workspace support. Automatic dispatch requires a compatible native executable and a successful session check.
- Claude and script launchers use manual handoff. Other detected tools may be listed as terminal only.
- Kestrel never types into a trust or sign-in dialog. If startup cannot be verified, choose **Open in Runtime**, handle any prompts yourself and confirm the agent input is ready. Use **Copy task**, paste and submit it yourself, then **Collect report** after completion.

### Reading task progress

The main controls stay visible while reports scroll. Use **Agents** to change reviewers and **Latest** to return to the report. Validation warnings clear when you correct the input.

After a failed lead, inspect Changes and choose **Edit task or change lead** to recover the draft. You decide when to run it again. If all reviewers fail, select another reviewer and share the lead report again without repeating the lead task.

- **Checking CLI** and **Starting session** happen before dispatch. The session has 25 seconds to become ready after the CLI checks.
- **Task sent** means Kestrel wrote to the agent connection. **Turn started** indicates a Codex acknowledgement. **Agent working** and **Receiving response** reflect provider events.
- After 15 seconds without progress, Team shows a countdown. Automatic sessions stop after 60 seconds without meaningful activity. Reviews have a 120-second total limit and lead tasks have a 320-second total limit. Routine usage and session metadata do not reset the idle timer.
- **Opening Runtime** and **Collecting report** identify manual actions. **Stop tracking** ignores late reports. Manual sessions can keep running. Check Runtime and Changes before resubmitting interrupted work.
- Codex errors without a thread ID now interrupt the session instead of leaving it waiting for completion.

### Chat layout

The sidebar and expanded in-window chat have clearer headings, compact navigation, more readable message spacing and a revised composer. The expanded view uses the home background. The workspace, attachment and model controls stay together as the panel narrows.

## Workspace chat

- Chat with ChatGPT or OpenRouter in the sidebar or expanded view. Search, rename, pin and delete saved chats.
- Select a workspace and ask about your code. Kestrel prioritizes the active selection, files named in your prompt and common entry points.
- **Share code from workspace** defaults to on. Each message without manual attachments can send up to 32 KiB of source excerpts to the provider. Turn it off for private projects. Ignore rules and filename filters cannot detect every secret.
- Attach files manually to supply specific context. Ordinary chat is read-only. Team agents can make changes.

## Install

Run `Kestrel_1.0.2_x64-setup.exe`. Setup works offline and installs for the current Windows user. Its optional components can be selected independently.

If Setup finds an existing Kestrel installation for your Windows account, it shows **Update** and replaces the application in its current folder. Close Kestrel before updating. Your settings, PATH choice and Explorer integration are preserved. This also applies when the installed version already says 1.0.2.

- **Add Kestrel to PATH (current user)** enables `kestrel .` from a newly opened terminal. Kestrel also accepts a quoted folder or file path.
- **Add Open with Kestrel to Explorer** adds the command to folder and folder-background context menus. In Windows 11, check **Show more options** if the entry is absent from the compact menu.

Use **Installed apps** in Windows Settings to uninstall. Setup removes the integrations it installed.

## Portable executable

Run `Kestrel_1.0.2_x64.exe` to launch directly. See `SHA256SUMS.txt` for file verification and `THIRD-PARTY-LICENSE.txt` for bundled notices.

## Build and verify

Use the Windows verification and packaging commands in [README.md](README.md). See [SECURITY-MAINTENANCE.md](SECURITY-MAINTENANCE.md) for signing and clean-machine acceptance.
