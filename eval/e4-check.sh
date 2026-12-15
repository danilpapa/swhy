#!/usr/bin/env bash
# Reproducible E4 quality checks and their complete command output.
set -euo pipefail
cd "$(dirname "$0")/.."
python3 - <<'PY'
import datetime, json, pathlib, re, subprocess, sys

def git(*args):
    return subprocess.check_output(['git', *args], text=True).strip()
def dirty():
    return bool(git('status', '--porcelain', '--untracked-files=all', '--', '.', ':(exclude)eval/results', ':(exclude).codex/agents/*.toml', ':(exclude)docs/work/E4-status.md'))
head = git('rev-parse', 'HEAD')
if dirty():
    sys.exit('E4 checks require committed sources')
day = datetime.date.today().isoformat()
base = pathlib.Path('eval/results')
log_path = base / f'E4-check-{day}.txt'
commands = [ ['cargo', 'fmt', '--check'], ['cargo', 'clippy', '--all-targets', '--', '-D', 'warnings'], ['cargo', 'test', '--workspace'] ]
results = []
with log_path.open('w') as log:
    for command in commands:
        log.write('$ ' + ' '.join(command) + '\n')
        log.flush()
        code = subprocess.run(command, stdout=log, stderr=subprocess.STDOUT).returncode
        results.append({'command':command,'exit_code':code})
        if code:
            break
text = log_path.read_text()
passed = sum(map(int,re.findall(r'test result: ok\. (\d+) passed',text)))
failed = sum(map(int,re.findall(r'test result: .*?; (\d+) failed',text)))
unchanged = git('rev-parse','HEAD') == head and not dirty()
ok = len(results)==3 and all(r['exit_code']==0 for r in results) and unchanged
result = {'head_sha':head, 'command':'eval/e4-check.sh', 'params':{'commands':commands,'source_exclusions':['eval/results/','.codex/agents/*.toml','docs/work/E4-status.md']}, 'metrics':{'commands':results,'tests_passed':passed,'tests_failed':failed,'source_unchanged':unchanged,'ok':ok,'log':str(log_path)}}
(base / f'E4-check-{day}.json').write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n')
print(json.dumps(result['metrics'],ensure_ascii=False))
sys.exit(0 if ok else 1)
PY
