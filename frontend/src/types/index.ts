export interface ErrorRecord {
  id: string;
  hash: string;
  message: string;
  stack: string | null;
  context: Record<string, unknown> | null;
  count: number;
  first_seen_at: string;
  last_seen_at: string;
}
