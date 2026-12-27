// Posts a release to the Discord channel of the webhook in DISCORD_WEBHOOK_URL, with the version's
// section of the changelog. The Release workflow runs it. Without the variable it only prints the
// message.
//
//   node scripts/announce-release.mjs <version> <release page> <CHANGELOG.md>

import { readFileSync } from "node:fs";

const [version, page, changelogFile] = process.argv.slice(2);
if (!changelogFile) {
  console.error("Use: node scripts/announce-release.mjs <version> <release page> <CHANGELOG.md>");
  process.exit(1);
}

const lines = readFileSync(changelogFile, "utf8").split(/\r?\n/);
const start = lines.findIndex((l) => l.trim() === `**${version}**`);
if (start < 0) {
  console.error(`${changelogFile} has no **${version}** section.`);
  process.exit(1);
}
const end = lines.findIndex((l, i) => i > start && /^\*\*\d/.test(l));
let changes = lines.slice(start + 1, end < 0 ? undefined : end).join("\n").trim();

// Discord refuses an embed whose description is over 4096 characters.
const LIMIT = 3800;
if (changes.length > LIMIT) {
  changes = `${changes.slice(0, changes.lastIndexOf("\n", LIMIT))}\n- … and more on the release page.`;
}

const message = {
  embeds: [
    {
      title: `Strata ${version} is available`,
      url: page,
      color: 0xee8f3f,
      description: `${changes}\n\n**[Download it](${page})**, or click **Update** in Strata if you already have it.`,
    },
  ],
  allowed_mentions: { parse: [] },
};

if (!process.env.DISCORD_WEBHOOK_URL) {
  console.log(JSON.stringify(message, null, 2));
} else {
  const webhook = new URL(process.env.DISCORD_WEBHOOK_URL);
  // Otherwise Discord answers before posting the message, so a failure to post it goes unreported.
  webhook.searchParams.set("wait", "true");
  const response = await fetch(webhook, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(message),
  });
  if (!response.ok) {
    console.error(`Discord refused the message: ${response.status} ${await response.text()}`);
    process.exit(1);
  }
  console.log(`Announced Strata ${version} on Discord.`);
}
