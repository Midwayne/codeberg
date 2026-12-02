/** Durable background job kinds; each runs through the shared learning queue. */
export type KnowledgeJobType =
  | 'extract_knowledge'
  | 'extract_dataset'
  | 'consolidate_knowledge'
  | 'evaluate_output'
  | 'extract_profile'
  | 'sync_portable'
  | 'rewrite_portable';

export type JobStatus = 'pending' | 'processing' | 'completed' | 'failed';

export type FailureCategory =
  | 'NETWORK_ERROR'
  | 'MODEL_ERROR'
  | 'RATE_LIMITED'
  /** The provider answered that it cannot serve now: 5xx, overloaded, or a rejected key. */
  | 'PROVIDER_UNAVAILABLE'
  | 'REPOSITORY_UNAVAILABLE'
  | 'INVALID_RESPONSE'
  | 'PROCESS_CRASH'
  | 'PERMANENT_ERROR';

export interface KnowledgeJob {
  job_id: string;
  type: KnowledgeJobType;
  interaction_id: string;
  source_revision?: string;
  extraction_version?: number;
  source_code_revision?: string;
  /** Source-change refreshes can be paused independently of solved feedback. */
  source_refresh?: boolean;
  created_at: string;
  updated_at: string;
  attempt_count: number;
  status: JobStatus;
  last_error?: string;
  last_error_category?: FailureCategory;
  last_attempt_at?: string;
  next_attempt_at?: string;
  lease_expires_at?: string;
  rerun_requested?: boolean;
  /** Times the job was retried after using up its attempts, e.g. after a long outage. */
  retry_cycles?: number;
}
