#!/usr/bin/env python3
"""Scan every blob and commit message in the whole Git history for secrets and private data.

Run before making the repository public, and again before each release:

    python scripts/history_scan.py            # all refs (git rev-list --all)
    python scripts/history_scan.py --head     # current tree only

Never prints a matched value in full: only path, first commit, kind and the first 4 characters.
Exit code 1 when anything outside the reviewed allow-list is found.
"""
import argparse, collections, math, re, subprocess, sys

PATTERNS = [
    ('private-key', rb'-----BEGIN (?:RSA |EC |OPENSSH |DSA |ENCRYPTED |PGP )?PRIVATE KEY(?: BLOCK)?-----'),
    ('minisign-secret-key', rb'minisign (?:encrypted )?secret key'),
    ('age-secret-key', rb'AGE-SECRET-KEY-1[0-9A-Z]{20,}'),
    ('github-token', rb'\b(?:github_pat_[A-Za-z0-9_]{30,}|gh[pousr]_[A-Za-z0-9]{30,})\b'),
    ('aws-key', rb'\b(?:AKIA|ASIA)[0-9A-Z]{16}\b'),
    ('stripe-key', rb'\b(?:sk|rk|pk)_(?:live|test)_[A-Za-z0-9]{16,}\b'),
    ('stripe-webhook-secret', rb'\bwhsec_[A-Za-z0-9]{20,}\b'),
    ('slack-token', rb'\bxox[abposr]-[A-Za-z0-9-]{10,}\b'),
    ('google-api-key', rb'\bAIza[0-9A-Za-z_-]{35}\b'),
    ('zrzur-bot-token', rb'\bzrzur_bot_[A-Za-z0-9]{10,}\.[A-Za-z0-9_-]{16,}\b'),
    ('livekit-key', rb'\bAPI[A-Za-z0-9]{12}\b'),
    ('sendgrid-key', rb'\bSG\.[A-Za-z0-9_-]{20,}\.[A-Za-z0-9_-]{20,}\b'),
    ('jwt', rb'\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}'),
    ('url-with-password', rb'[a-z][a-z0-9+.-]*://[^/\s:@"\']+:[^/\s@"\']{3,}@[^\s"\']+'),
    ('assignment-secret', rb'(?i)\b(?:password|passwd|secret|api[_-]?key|access[_-]?key|session[_-]?token|bot[_-]?token|x-session-token|x-bot-token|auth[_-]?token|private[_-]?key)\b["\']?\s*[:=]\s*["\'][^"\'\s{}<>$]{8,}["\']'),
    ('ssh-config', rb'(?m)^\s*(?:Host|HostName|IdentityFile)\s+\S+'),
    ('ipv4', rb'\b(?:25[0-5]|2[0-4]\d|1?\d?\d)(?:\.(?:25[0-5]|2[0-4]\d|1?\d?\d)){3}\b'),
    ('email', rb'\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b'),
    ('local-path', rb'(?:\b[C-Z]:[\\/]+(?:[Uu]sers|zrzur-work)\b|(?<![\w.~/-])/home/[a-z]+/|(?<![\w.~/-])/Users/[a-z]+/)'),
    ('internal-note', rb'(?i)\b(?:native-test/security|security review|HANDOVER|do not publish|private repo)\b'),
]
PATTERNS = [(k, re.compile(p)) for k, p in PATTERNS]
HIGH_ENTROPY = re.compile(rb'["\'=:\s]([A-Za-z0-9+/_-]{32,})["\'\s,;]')
SENSITIVE_NAMES = re.compile(r'(?i)(^|/)(\.env(?!\.example)[^/]*|revolt\.toml|livekit\.ya?ml|creds?\.json|credentials\.json|accounts?\.json|tokens?\.json|id_rsa|id_ed25519|[^/]*\.(?:pem|key|pfx|p12|jks|keystore|har|log|dump|bson|sqlite3?|bak))$')

ALPHABET = re.compile(rb'ABCDEFGH|abcdefgh|0123456789')
PUBLIC_KEYS = {'apps/desktop/keys/update.pub'}  # minisign public key, public by design
# Reviewed values that are public by design (lower-case substrings of the match).
ALLOW = {
    'email': ('noreply@', '@users.noreply.github.com', '@zrzur.com', '@zrzur.test', '.example', '@example.', '@localhost', 'git@github.com',
              '@2x', '@3x', '@1x', 'name@', 'nom@', 'nombre@', 'user@', 'email@', 'a@b.', 'x@y.', 'me@c', 'p@a.', 'pw@a',
              '@evil.', 'a@gmail.com', '@checkout.stripe.com', '@player.kick.com', 'l@o.sm'),
    'ipv4': ('127.0.0.1', '0.0.0.0', '255.255.255.', '1.1.1.1', '8.8.8.8', '10.0.0.', '192.168.', '169.254.'),
}

# Findings reviewed by a person as harmless (path, kind, first 4 characters), one per line.
REVIEWED_FILE = 'scripts/history_scan_reviewed.tsv'

def reviewed():
    try:
        lines = open(REVIEWED_FILE, encoding='utf-8').read().splitlines()
    except FileNotFoundError:
        return set()
    return {tuple(l.split('\t')[:3]) for l in lines if l and not l.startswith('#')}

def git(*args, **kw):
    return subprocess.check_output(['git', *args], **kw)

def entropy(s):
    c = collections.Counter(s)
    return -sum(n / len(s) * math.log2(n / len(s)) for n in c.values())

def first4(m):
    return m[:4].decode('utf-8', 'replace')

def allowed(kind, value, path=''):
    v = value.decode('utf-8', 'replace').lower()
    if kind == 'ipv4' and path.endswith('.svg'):
        return True  # path coordinates, not addresses
    if kind == 'ipv4':
        parts = [int(x) for x in v.split('.')]
        if parts[0] in (0, 10, 127) or parts[:2] == [192, 168] or (parts[0] == 172 and 16 <= parts[1] <= 31):
            return True  # private/loopback, still reported once per file under --verbose
        if any(n > 255 for n in parts) or parts[0] < 1:
            return True
        # version-like numbers (e.g. 1.2.3.4 in Cargo/Unicode data) are not addresses
        if max(parts) < 30:
            return True
    return any(a in v for a in ALLOW.get(kind, ()))

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--head', action='store_true')
    ap.add_argument('--skip', default='^vendor/|^Cargo\\.lock$|^PUBLIC_SOURCE_MANIFEST\\.json$|^scripts/history_scan|\\.(?:ttf|otf|woff2?|webp|png|jpe?g|ico|wav|ogg|bin)$',
                    help='regex of paths whose content is not scanned (names are still checked)')
    args = ap.parse_args()
    revs = ['HEAD'] if args.head else ['--all']
    objs = git('rev-list', '--objects', *revs).decode().splitlines()
    blob_paths = {}
    for line in objs:
        if ' ' in line:
            oid, path = line.split(' ', 1)
            blob_paths.setdefault(oid, path)
    findings = []
    names = set(blob_paths.values())
    for path in sorted(names):
        if SENSITIVE_NAMES.search(path):
            findings.append((path, '-', 'sensitive-file-name', ''))
    skip = re.compile(args.skip)
    todo = [(o, p) for o, p in blob_paths.items() if not skip.search(p)]
    types = git('cat-file', '--batch-check', input=''.join(o + '\n' for o, _ in todo).encode()).decode().splitlines()
    todo = [t for t, ty in zip(todo, types) if ty.split()[1] == 'blob']
    out = git('cat-file', '--batch', input=''.join(o + '\n' for o, _ in todo).encode())
    off = 0
    for oid, path in todo:
        end = out.index(b'\n', off)
        size = int(out[off:end].split()[2])
        data = out[end + 1:end + 1 + size]
        off = end + size + 2
        if len(data) > 10 * 1024 * 1024:
            findings.append((path, oid[:8], 'oversized-blob', ''))
        seen = set()
        for kind, rx in PATTERNS:
            for m in rx.finditer(data):
                val = m.group(0)
                if allowed(kind, val, path) or (kind, val) in seen:
                    continue
                seen.add((kind, val))
                findings.append((path, oid[:8], kind, first4(val)))
        for m in HIGH_ENTROPY.finditer(data):
            s = m.group(1)
            if (entropy(s.decode()) > 4.5 and not re.fullmatch(rb'[0-9a-f]+', s) and (b'h', s) not in seen
                    and not ALPHABET.search(s) and path not in PUBLIC_KEYS):
                seen.add((b'h', s))
                findings.append((path, oid[:8], 'high-entropy', first4(s)))
    # commit messages
    log = git('log', *revs, '--format=%H%x00%B%x01').split(b'\x01')
    for entry in log:
        if b'\x00' not in entry:
            continue
        h, body = entry.strip().split(b'\x00', 1)
        for kind, rx in PATTERNS:
            for m in rx.finditer(body):
                if not allowed(kind, m.group(0)):
                    findings.append(('[commit message]', h.decode()[:8], kind, first4(m.group(0))))
    ok = reviewed()
    findings = [f for f in findings if (f[0], f[2], f[3]) not in ok]
    for f in findings:
        print('\t'.join(f))
    print(f'{len(findings)} findings (not counting {len(ok)} reviewed) in {len(todo)} blobs; review each. Values are never printed.', file=sys.stderr)
    return 1 if findings else 0

if __name__ == '__main__':
    sys.exit(main())
