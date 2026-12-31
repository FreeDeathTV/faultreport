export type Status = 'active' | 'resolved';

export interface Project {
  name: string;
  dsn: string;
}

export interface ErrorSummary {
  id: string;
  hash: string;
  message: string;
  count: number;
  status: Status;
  first_seen_at: string;
  last_seen_at: string;
}

export interface ErrorRecord extends ErrorSummary {
  stack: string | null;
  context: Record<string, unknown> | null;
}
