"""Reject incompatible engine snapshots before a checksum is produced."""
import os
import re
import subprocess
import tempfile
from pathlib import Path

GLIBC_LIMIT = (2, 35)


def output(*args):
    return subprocess.check_output(args, text=True, env=dict(os.environ, LC_ALL='C'))


def verify_glibc(text):
    versions = {tuple(map(int, v.split('.'))) for v in re.findall(r'\bGLIBC_(\d+(?:\.\d+)+)', text)}
    if not versions or max(versions) > GLIBC_LIMIT or 'GLIBC_PRIVATE' in text:
        raise ValueError(f'Expected GLIBC 2.35 or earlier, found {sorted(versions)}')
    return '.'.join(map(str, max(versions)))


def verify_macho(path, arch):
    expected = {'x86_64': 'x86_64', 'aarch64': 'arm64'}[arch]
    if output('lipo', '-archs', path).strip() != expected:
        raise ValueError(f'Wrong Mach-O architecture for {path}')
    deps = output('otool', '-L', path).splitlines()[1:]
    if not deps or any(not line.strip().startswith(('/usr/lib/', '/System/Library/')) for line in deps):
        raise ValueError(f'Unexpected non-system dependencies for {path}: {deps}')
    versions = re.findall(r'^\s*minos\s+(\d+\.\d+)', output('otool', '-l', path), re.M)
    if not versions or any(tuple(map(int, v.split('.'))) > (13, 0) for v in versions):
        raise ValueError(f'Unexpected deployment target for {path}: {versions}')
    print(f'{path.name}: {expected}, minos {versions}, libraries {deps}')


def verify_package(root, system, arch):
    binary = root / 'crexe'
    if system == 'linux':
        if arch != 'x86_64':
            raise ValueError('Only Linux x86_64 has a validated packaging baseline')
        for path in root.rglob('*'):
            if not path.is_file():
                continue
            with path.open('rb') as source:
                elf = source.read(4) == b'\x7fELF'
            if elf:
                maximum = verify_glibc(output('readelf', '-W', '--version-info', path))
                print(f'{path.name}: maximum required GLIBC {maximum}')
            elif path == binary:
                raise ValueError('Expected an ELF engine')
    elif system == 'macos':
        verify_macho(binary, arch)
        with tempfile.TemporaryDirectory() as work:
            env = dict(os.environ, CREXE_HOME=work)
            for command in ('install', 'associate'):
                subprocess.run([binary, command], env=env, check=True)
            app = Path(work) / 'releases/v1/CREXE.app'
            try:
                verify_macho(app / 'Contents/MacOS/CREXE', arch)
                subprocess.run(['codesign', '--verify', '--strict', app], check=True)
            finally:
                subprocess.run([binary, 'unassociate'], env=env, check=True)
