export function isValidUsername(s: string): boolean {
  return /^\w{3,20}$/.test(s);
}

export function isValidPassword(s: string): boolean {
  return typeof s === "string" && s.length >= 6 && s.length <= 200;
}

export function usernameToEmail(username: string): string {
  return `${username.toLowerCase()}@terminal-united.local`;
}
