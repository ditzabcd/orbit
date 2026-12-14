"""Archive checks and process-level benchmarks on native hosted runners."""
import hashlib
import json
import os
from pathlib import Path
import platform
import signal
import statistics
import subprocess as sp
import tarfile
import tempfile
import time
import zipfile
from contextlib import contextmanager
import psutil

win = os.name == 'nt'
suffix = '.exe' if win else ''
binary = Path('target/release/orbit' + suffix).resolve()
desktop = Path('desktop/orbit.exe').resolve() if win else binary
fixture = Path('fixture' + suffix).resolve()
evidence = Path('evidence').resolve()
evidence.mkdir(exist_ok=True)
dist = Path('dist').resolve()
dist.mkdir(exist_ok=True)
sp.run(['rustc', '--edition=2024', 'ci/fixture.rs', '-o', fixture], check=True)
version = sp.check_output([binary, '--version'], text=True).strip().split()[-1]
tag = 'v' + version
if os.getenv('GITHUB_REF_TYPE') == 'tag':
    assert os.environ['GITHUB_REF_NAME'] == tag
archive = dist / ('orbit-' + tag + ('-windows-x86_64.zip' if win else '-linux-x86_64.tar.gz'))
with tempfile.TemporaryDirectory() as tmp:
    if win:
        with zipfile.ZipFile(archive, 'w', zipfile.ZIP_DEFLATED) as z:
            z.write(binary, binary.name)
        with zipfile.ZipFile(archive) as z:
            z.extractall(tmp)
    else:
        with tarfile.open(archive, 'w:gz') as z:
            z.add(binary, binary.name)
        with tarfile.open(archive) as z:
            z.extract(binary.name, tmp)
    extracted = Path(tmp) / binary.name
    assert hashlib.sha256(extracted.read_bytes()).digest() == hashlib.sha256(binary.read_bytes()).digest()
    sp.run([extracted, '--help'], check=True)
(dist / (archive.name + '.sha256')).write_text(hashlib.sha256(archive.read_bytes()).hexdigest() + '  ' + archive.name + '\n')
stats = {'os': platform.platform(), 'runner': os.getenv('ImageVersion'), 'bytes': binary.stat().st_size}
times = []
for _ in range(10):
    begin = time.perf_counter()
    sp.run([binary, '--help'], check=True, stdout=sp.DEVNULL)
    times.append((time.perf_counter() - begin) * 1000)
stats.update(help_median_ms=statistics.median(times), help_sd_ms=statistics.pstdev(times))
os.environ.update(XDG_CONFIG_HOME=str(evidence.parent / 'profile'), APPDATA=str(evidence.parent / 'profile'))
base = [binary, '--adb', fixture, '--json']


def check(*args, status=0, **env):
    p = sp.run([*base, *args], stdin=sp.DEVNULL, capture_output=True, timeout=15, env={**os.environ, **env})
    print(args, p.returncode, p.stdout[:300], p.stderr[:200], flush=True)
    assert p.returncode == status and b'\033' not in p.stdout
    response = json.loads(p.stdout)
    assert response['ok'] == (status == 0)
    return response.get('data')


def idle(process):
    time.sleep(2)
    assert process.poll() is None
    proc = psutil.Process(process.pid)
    proc.cpu_percent()
    samples = []
    for _ in range(30):
        time.sleep(1)
        samples.append(proc.memory_info().rss / 2**20)
    return dict(cpu_percent=proc.cpu_percent(), rss_mib=statistics.median(samples), sd_mib=statistics.pstdev(samples))


@contextmanager
def working_folder():
    previous = Path.cwd()
    with tempfile.TemporaryDirectory() as tmp:
        os.chdir(tmp)
        try:
            yield
        finally:
            os.chdir(previous)


with working_folder():
    assert check('devices')[0]['serial'] == 'DEMO'
    check('info', MULTI='1', status=3)
    assert check('info', '--serial', 'DEMO', MULTI='1')['connection'] == 'USB'
    battery = check('battery')
    assert battery['percent'] == 0 and battery['temperature_c'] == 27.5
    assert battery['voltage_mv'] is None and battery['charging_status'] == 'discharging'
    check('files', 'list', '/sdcard/Download')
    check('files', 'delete', '/sdcard/example', status=4)
    check('invalid', status=2)
    check('apps', 'list', '--help')
    assert sp.run([binary], stdin=sp.DEVNULL, capture_output=True, timeout=5).returncode == 0
    file = Path("-demo ' 雪.txt")
    file.write_bytes(b'abc')
    check('push', './' + str(file), '/sdcard/Download/', '--verify')
    assert Path('final').read_bytes() == b'abc'
    check('push', './' + str(file), '/sdcard/Download/', '--verify', MODE='full', status=4)
    assert not Path('upload').exists()
    check('pull', '/sdcard/a', 'copy', '--verify')
    assert Path('copy').read_bytes() == b'abc'
    Path('copy').write_bytes(b'old')
    for mode in ('partial', 'denied', 'mismatch', 'offline'):
        check('pull', '/sdcard/a', 'copy', '--verify', '--overwrite', '--yes', MODE=mode, status=3 if mode == 'offline' else 4)
        assert Path('copy').read_bytes() == b'old' and not list(Path().glob('.tmp*'))
    if not win:
        p = sp.Popen([*base, 'pull', '/sdcard/a', 'cancel'], env={**os.environ, 'MODE': 'slow'}, stdout=sp.PIPE)
        time.sleep(0.5)
        p.send_signal(signal.SIGINT)
        assert json.loads(p.communicate(timeout=5)[0])['code'] == 130 and not Path('cancel').exists()
        assert sp.run([binary, '-gui'], env={k: v for k,v in os.environ.items() if k not in ('DISPLAY','WAYLAND_DISPLAY')}).returncode == 4
    p = sp.Popen([*base, 'pull', '/sdcard/a', 'large'], env={**os.environ, 'MODE': 'large'})
    proc = psutil.Process(p.pid)
    peak = 0
    while p.poll() is None:
        try:
            peak = max(peak, proc.memory_info().rss)
        except psutil.NoSuchProcess:
            break
        time.sleep(.005)
    assert p.wait() == 0 and Path('large').stat().st_size == 2**30
    stats['transfer_peak_mib'] = peak / 2**20
    Path('large').unlink()
    Path('Downloads/Documents').mkdir(parents=True)
    Path('Downloads/Recordings').mkdir()
    Path('Downloads/release.apk').write_bytes(bytes(8542000))
    Path('Downloads/photo.jpg').write_bytes(bytes(2516582))
    Path('Downloads/notes.txt').write_bytes(bytes(12288))
    Path('copy').unlink()
    Path('final').unlink()
    file.unlink()
    check('settings', 'folder', 'Downloads')
    if win:
        from winpty import PtyProcess
        terminal = PtyProcess.spawn([str(binary), '-tui', '--adb', str(fixture)], dimensions=(32,120))
        try:
            proc = psutil.Process(terminal.pid)
            time.sleep(2)
            assert terminal.isalive()
            proc.cpu_percent()
            samples = []
            for _ in range(30):
                time.sleep(1)
                samples.append(proc.memory_info().rss / 2**20)
            stats['tui'] = dict(cpu_percent=proc.cpu_percent(), rss_mib=statistics.median(samples), sd_mib=statistics.pstdev(samples))
            terminal.write('q')
        finally:
            terminal.close()
    else:
        import pty
        import fcntl
        import struct
        import termios
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH',32,120,0,0))
        p = sp.Popen([binary, '-tui', '--adb', fixture], stdin=slave, stdout=slave)
        try:
            stats['tui'] = idle(p)
            os.write(master, b'q')
            assert p.wait(timeout=5) == 0
        finally:
            if p.poll() is None:
                p.kill()
            os.close(master)
            os.close(slave)
    (evidence / 'metrics.json').write_text(json.dumps(stats, indent=2))
    p = sp.Popen([desktop, '-gui', '--adb', fixture])
    try:
        stats['gui'] = idle(p)
        if not win:
            maps = psutil.Process(p.pid).memory_maps()
            stats['gui_mappings_mib'] = {Path(m.path).name: round(m.rss / 2**20, 2) for m in maps if m.rss > 2**20}
            window = sp.check_output(['xdotool','search','--onlyvisible','--name','ORBIT'], text=True).splitlines()[-1]
            for name, width in [('files',1032),('narrow',620)]:
                sp.run(['xdotool','windowsize',window,str(width),'620'],check=True)
                time.sleep(1)
                sp.run(['import','-window',window,evidence / (name+'.png')],check=True)
    finally:
        p.terminate()
        p.wait(timeout=10)
    print(stats)
    (evidence / 'metrics.json').write_text(json.dumps(stats, indent=2))
    with open(os.environ['GITHUB_STEP_SUMMARY'], 'a') as summary:
        summary.write('```json\n' + json.dumps(stats, indent=2) + '\n```\n')
