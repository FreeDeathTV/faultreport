export interface ErrorSummary {
  id: string;
  hash: string;
  message: string;
  count: number;
  first_seen_at: string;
  last_seen_at: string;
}

export interface ErrorRecord extends ErrorSummary {
  stack: string | null;
  context: Record<string, unknown> | null;
}
