create table public.remotepc_releases (
    version_code integer primary key check (version_code > 0),
    version_name text not null check (length(version_name) between 1 and 32),
    apk_path text unique not null check (apk_path ~ '^[A-Za-z0-9_-]+[.]apk$'),
    sha256 text not null check (sha256 ~ '^[0-9a-f]{64}$'),
    size_bytes bigint not null check (size_bytes between 1 and 104857600),
    published_at timestamptz not null default now()
);
alter table public.remotepc_releases enable row level security;
revoke all on public.remotepc_releases from public, anon, authenticated;
grant select on public.remotepc_releases to anon, authenticated;
grant select,insert,update,delete on public.remotepc_releases to service_role;
create policy remotepc_read_releases on public.remotepc_releases for select to anon,authenticated using (true);
insert into storage.buckets(id,name,public,file_size_limit,allowed_mime_types)
values ('remotepc-apk','remotepc-apk',true,104857600,array['application/vnd.android.package-archive','application/octet-stream']);

