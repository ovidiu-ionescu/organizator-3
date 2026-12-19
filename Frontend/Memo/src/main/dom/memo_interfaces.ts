/**
 * @prettier
 *
 * Defines the data types used in the front end
 * The ones ending in DTO are coming from the server
 */
export interface Memo {
  id:           number;
  text:         string;
  memogroup?:   IdName;
  timestamp?:   number;
  user?:        IdName;
  readonly?:    boolean;
  /// Whether the requester owns this memo. Only the owner may put it in a different group, so
  /// the editor needs to know. Left undefined where it is not known — a memo cached before this
  /// field existed, or one that has never been to the server — and the UI treats "not known" as
  /// not its business to restrict.
  owned?:       boolean;
  /// Whether this holds changes the server has not seen. Read from the cached record, which
  /// keeps the server's copy beside the local one; undefined when the memo is not in the cache
  /// at all, as an unsaved new memo is.
  dirty?:       boolean;
}

export interface IdName {
  id:           number;
  name:         string;
}

export type Requester = IdName;

export interface ServerMemo {
  id:           number;
  memogroup?:    IdName;
  user:          IdName;
  title:         string;
  memotext:      string;
  savetime?:     number;
  access_level?: number;
}

/// Comes from server
export interface ServerMemoReply {
  memo:         ServerMemo;
  requester:    Requester;
}

/// A file linked to a memo (filestore.memo_id), as the delete confirmation asks about it.
export interface MemoFile {
  id:           string;
  filename:     string | null;
}

export interface MemoFileListDTO {
  files:        MemoFile[];
  requester:    Requester;
}

export interface MemoTitle {
  id:           number;
  title:        string;
  group_id:     Undef<number>;
  userId:       Undef<number>;
  status:    Undef<MemoStatus>
}

/**
 * One version as `GET /memo/{id}/history` gives it: the state the memo held before a change,
 * stored as the same title and body columns the memo itself is read from.
 */
export interface ServerMemoHistory {
  id:           number;
  memo_id:      number;
  title:        string | null;
  memotext:     string | null;
  savetime:     number | null;
  /// The group the memo was in at that version; null when it had none, or when the group has
  /// since been deleted.
  memogroup:    IdName | null;
  user:         IdName;
  saveuser:     IdName | null;
}

/// The history answer: the memo as it is now, every version before it, and who asked.
export interface MemoHistoryReply {
  memo:         ServerMemo;
  history:      ServerMemoHistory[];
  requester:    Requester;
}

/// comes from server
export interface MemoTitleDTO {
  id:           number;
  title:        string;
  user_id:      number;
  savetime:     number;
}

/// comes from server
export interface MemoTitleListDTO {
  memos:         MemoTitleDTO[];
  requester:     Requester;
}

export interface CacheMemo {
  id:           number;
  local:        Memo;
  server?:      Memo;
}

export interface AccessTime {
  id:           number;
  last_access:  number;
}

export interface PasswordThen {
  then?: {
    // resolve: <T>(value?: T | PromiseLike<T>) => void;
    resolve: (value: string | PromiseLike<string>) => void;
    reject: (reason?: any) => void;
  }
}

export interface GenericReject {
  (reason: any): void;
}

export interface UpdateMemoLogic {
  (
    memo:    Memo, 
    db_memo: CacheMemo, 
    resolve: (value?: Memo | PromiseLike<Memo>) => void, 
    reject:  GenericReject,
  ): CacheMemo
}

export interface HasType {
  type: string;
}

export interface GroupList {
  memogroup: IdName;
}

// Example:
// "memo_group_id":2,"memo_group_name":"Mihaela","user_group_id":1,"user_group_name":"Ionescu","user_id":1,"username":"ovidiu","access":2
export interface PermissionDetailLine {
  memo_group_id:   number;
  memo_group_name: string;
  user_group_id:   number;
  user_group_name: string;
  user_id:         number;
  username:        string;
  access:          number;
}

export interface ExplicitPermissions {
  permissions: PermissionDetailLine[];
  requester:   Requester;
}

///////////////////////////////////////////////////////////////
// filestore diagnostic, comes from the server

export interface FileStoreDiagnostics {
  filestore: {
    db_only: {
      filename: string;
      id: string;
      memo_group_id: number | null; // Assuming it could be a number or null
      uploaded_on: number;
      user_id: number;
    }[]; // Array of db_only objects
    dir_only: {
      filename: string;
    }[]; // Array of dir_only objects
  };
  requester: Requester;
}

export interface MemoStats {
  data: {
    username: string;
    user_id: number;
    total: number;
    shared: number;
  }[];
  total: number;
}

export interface UserGroupsPerUser {
  owner: IdName;
  groups: {
    id: number;
    name: string;
    users: IdName[];
  }[]
}

export interface UserGroups {
  usergroups: {
    id: number;
    name: string;
    users: IdName[];
  }[];
  requester: Requester;
}

export interface MemoGroups {
  memogroups: {
    id: number;
    name: string;
    usergroups: {
      id: number;
      name: string;
      access: number;
      users: IdName[];
    }[];
    users: IdName[];
  }[];
  requester: Requester;
}

export type Undef<T> = T | undefined;
export type Nullable<T> = T | null;

export enum MemoStatus {
  New = "new",
  Dirty = "dirty",
  Cached = "cached",
  Server = "server",
  Shared = "shared",
}