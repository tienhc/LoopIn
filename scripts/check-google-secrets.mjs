const rawId = process.env.GOOGLE_CLIENT_ID ?? "";
const rawSecret = process.env.GOOGLE_CLIENT_SECRET ?? "";
const id = rawId.trim();
const secret = rawSecret.trim();

function isQuoted(value) {
  return (
    (value.startsWith('"') && value.endsWith('"')) ||
    (value.startsWith("'") && value.endsWith("'"))
  );
}

if (!id && !secret) {
  console.log(
    "::warning::GOOGLE_CLIENT_ID and GOOGLE_CLIENT_SECRET secrets are not set; Google sign-in will be disabled in the built installers.",
  );
  process.exit(0);
}

if (!id || !secret) {
  console.error("::error::Both GOOGLE_CLIENT_ID and GOOGLE_CLIENT_SECRET secrets must be set together.");
  process.exit(1);
}

if (rawId !== id) {
  console.log(
    "::warning::GOOGLE_CLIENT_ID contains leading or trailing whitespace/newline; it will be trimmed at runtime. Re-save the secret without extra blank lines.",
  );
}

if (rawSecret !== secret) {
  console.log(
    "::warning::GOOGLE_CLIENT_SECRET contains leading or trailing whitespace/newline; it will be trimmed at runtime. Re-save the secret without extra blank lines.",
  );
}

if (
  /\s/.test(id) ||
  id.startsWith("GOOGLE_CLIENT_ID=") ||
  isQuoted(id) ||
  !id.endsWith(".apps.googleusercontent.com")
) {
  console.error(
    "::error::GOOGLE_CLIENT_ID secret has an invalid format (expected a single-line *.apps.googleusercontent.com value without quotes, internal whitespace, or 'GOOGLE_CLIENT_ID=' prefix).",
  );
  process.exit(1);
}

if (/\s/.test(secret) || secret.startsWith("GOOGLE_CLIENT_SECRET=") || isQuoted(secret)) {
  console.error(
    "::error::GOOGLE_CLIENT_SECRET secret has an invalid format (expected a single-line value without quotes, internal whitespace, or 'GOOGLE_CLIENT_SECRET=' prefix).",
  );
  process.exit(1);
}

console.log("Google OAuth build secrets verified (format OK).");
