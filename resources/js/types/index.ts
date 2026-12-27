export type TaskStatus = 'todo' | 'in_progress' | 'done';
export type TaskPriority = 'high' | 'medium' | 'low';
export type SearchMode = 'hybrid' | 'text' | 'semantic';
export type VaultKind = 'personal' | 'work' | 'freelance';

export interface VaultSummary {
    id: number;
    slug: string;
    name: string;
    kind: string;
    is_default: boolean;
    notify_telegram: boolean;
    custom_host?: string | null;
    subdomain_mcp_url?: string | null;
    archived_at?: string | null;
}

export interface AuthUser {
    id: number;
    name: string;
    email: string;
}

export interface SharedProps {
    name: string;
    auth: {
        user: AuthUser | null;
    };
    status: string | null;
    vaults: VaultSummary[];
    currentVault: VaultSummary | null;
    [key: string]: unknown;
}

export interface CreatedOAuthClient {
    name: string;
    client_id: string;
    client_secret: string | null;
}

export interface FlashData {
    toast?: string;
    created_token?: string;
    created_oauth_client?: CreatedOAuthClient;
    [key: string]: unknown;
}

export interface DashboardStats {
    total_notes: number;
    total_chunks: number;
    total_links: number;
    broken_links: number;
    tasks_todo: number;
    tasks_in_progress: number;
    tasks_done: number;
    inbox_count: number;
    api_tokens_count: number;
}

export interface NoteSummary {
    id: number;
    path: string;
    title: string;
    folder: string;
    tags: string[];
    modified_at: string;
}

export interface DashboardTask {
    id: number;
    note_id: number;
    note_title: string;
    note_path: string;
    line: number;
    text: string;
    status: TaskStatus;
    priority: TaskPriority;
    due_on: string | null;
}

export interface FolderCount {
    folder: string;
    count: number;
}

export interface DashboardShowProps {
    stats: DashboardStats;
    recent_notes: NoteSummary[];
    upcoming_tasks: DashboardTask[];
    folders: FolderCount[];
}

export interface NoteTreeItem {
    id: number;
    path: string;
    title: string;
    folder: string;
}

export interface NotesFilters {
    folder: string | null;
    tag: string | null;
    q: string | null;
}

export interface NotesIndexProps {
    notes: NoteSummary[];
    all_notes_tree: NoteTreeItem[];
    folders: string[];
    tags: string[];
    filters: NotesFilters;
}

export interface NotesCreateProps {
    folders: string[];
    default_folder: string | null;
}

export interface NoteDetail {
    id: number;
    path: string;
    title: string;
    folder: string;
    frontmatter: Record<string, unknown>;
    tags: string[];
    modified_at: string;
    indexed_at: string;
}

export interface OutlinkItem {
    id: number;
    target_path: string;
    target_note_id: number | null;
    target_title: string | null;
    line: number;
    context: string;
}

export interface BacklinkItem {
    id: number;
    source_note_id: number;
    source_title: string;
    source_path: string;
    line: number;
    context: string;
}

export interface NoteTaskItem {
    id: number;
    note_id: number;
    line: number;
    text: string;
    status: TaskStatus;
    priority: TaskPriority;
    due_on: string | null;
}

export interface NoteMapItem {
    id: number;
    path: string;
    title: string;
}

export interface NotesShowProps {
    note: NoteDetail;
    content: string;
    missing_on_disk: boolean;
    outlinks: OutlinkItem[];
    backlinks: BacklinkItem[];
    tasks: NoteTaskItem[];
    note_map: NoteMapItem[];
}

export interface NotesEditProps {
    note: NoteDetail;
    content: string;
    missing_on_disk: boolean;
}

export interface GraphNode {
    id: number;
    path: string;
    title: string;
    folder: string;
    tags: string[];
    link_count: number;
}

export interface GraphEdge {
    id: number;
    source: number;
    target: number;
    target_path: string;
}

export interface GraphShowProps {
    nodes: GraphNode[];
    edges: GraphEdge[];
    broken_links_count: number;
    folders: string[];
}

export interface BoardTask {
    id: number;
    note_id: number;
    note_title: string;
    note_path: string;
    note_folder: string;
    line: number;
    text: string;
    status: TaskStatus;
    priority: TaskPriority;
    due_on: string | null;
}

export interface TasksFilters {
    priority: TaskPriority | null;
    folder: string | null;
    q: string | null;
}

export interface TasksIndexProps {
    tasks: BoardTask[];
    filters: TasksFilters;
    folders: string[];
}

export interface SearchHit {
    note_id: number;
    chunk_id: number;
    path: string;
    title: string;
    heading: string;
    breadcrumb: string;
    snippet: string;
    folder: string;
    modified_at?: string;
    tags?: string[];
    status?: string | null;
}

export interface SearchResponse {
    query: string;
    mode: SearchMode;
    results: SearchHit[];
}

export interface McpToolSummary {
    name: string;
    description: string;
}

export interface McpToolUsageItem {
    tool: string;
    total: number;
    errors: number;
}

export interface McpTokenActivityItem {
    api_token_id: number | null;
    token_name: string;
    total: number;
    errors: number;
    last_called_at: string;
}

export interface McpAuditSummary {
    window_days: number;
    total_calls: number;
    error_count: number;
    error_rate: number;
    top_tools: McpToolUsageItem[];
    token_activity: McpTokenActivityItem[];
}

export interface OAuthClientItem {
    id: number;
    name: string;
    client_id: string;
    redirect_uris: string[];
    is_public: boolean;
    is_dynamic: boolean;
    last_used_at: string | null;
    created_at: string;
}

export interface OAuthVaultInfo {
    slug: string;
    name: string;
    kind?: string;
}

export interface OAuthAuthorizeProps {
    client_name: string;
    client_id: string;
    redirect_uri: string;
    scope: string;
    state: string | null;
    code_challenge: string;
    code_challenge_method: string;
    resource: string;
    mcp_endpoint: string;
    vault?: OAuthVaultInfo | null;
}

export interface IntegrationsIndexProps {
    app_url: string;
    mcp_endpoint: string;
    subdomain_mcp_endpoint?: string | null;
    capture_endpoint: string;
    web_clip_endpoint: string;
    daily_harvest_endpoint?: string;
    telegram_webhook_endpoint: string;
    oauth_metadata_url: string;
    oauth_allow_dcr: boolean;
    oauth_clients: OAuthClientItem[];
    tools: McpToolSummary[];
    audit_summary: McpAuditSummary;
}

export interface ApiTokenVaultItem {
    id: number;
    slug: string;
    name: string;
    kind?: string;
}

export interface ApiTokenItem {
    id: number;
    name: string;
    abilities: string[];
    vaults?: ApiTokenVaultItem[];
    last_used_at: string | null;
    expires_at: string | null;
    created_at: string;
}

export interface ApiTokensIndexProps {
    tokens: ApiTokenItem[];
    available_abilities: string[];
    vaults?: VaultSummary[];
}

export interface VaultsIndexProps {
    vaults?: VaultSummary[];
    archived_vaults?: VaultSummary[];
    vault_host_suffix?: string | null;
}

export interface VaultsCreateProps {
    app_url?: string;
    vault_host_suffix?: string | null;
}

export type AutomationTrigger = 'schedule' | 'manual';
export type AutomationStatus = 'running' | 'succeeded' | 'failed';

export interface AutomationRunItem {
    id: number;
    name: string;
    trigger: AutomationTrigger;
    status: AutomationStatus;
    started_at: string;
    finished_at: string | null;
    summary: string;
    output: string;
}

export interface InboxStats {
    pending: number;
    synthesized: number;
    skipped: number;
}

export interface AutomationSummary {
    name: string;
    label: string;
    description: string;
    schedule_utc: string;
    schedule_wib: string;
    last_run_status: AutomationStatus | null;
    last_run_at: string | null;
}

export interface AutomationsIndexProps {
    runs: AutomationRunItem[];
    inbox_stats: InboxStats;
    automations: AutomationSummary[];
}
