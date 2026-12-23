import {createHmac} from "node:crypto";

interface Profile {
  type?: string;
  email?: string | null;
  workspaceName?: string | null;
}
export function accountTag(data:unknown, secret=process.env.CODEX_PROXY_ADMIN_SECRET):string|null {
  const profile=(data as {account?:Profile}|null)?.account;
  if (!secret || secret.length<16 || profile?.type!=="chatgpt" ||
      typeof profile.email!=="string" || !profile.email.trim() ||
      (profile.workspaceName!=null && typeof profile.workspaceName!=="string")) return null;
  const scope=JSON.stringify(["wd-quota-v1",profile.email.trim().toLowerCase(),profile.workspaceName??null]);
  return "acct_"+createHmac("sha256",secret).update(scope).digest("hex").slice(0,32);
}
