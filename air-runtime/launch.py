#!/usr/bin/env python3
"""Read an AIR descriptor and open its original SWF in this Linux runtime."""

import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
AIR_NAMESPACE = 'http://ns.adobe.com/air/application/'
# This build uses symbol 8190 exclusively for handPoint and ropePoint guides.
FISHAO_2_14_1_SWF = '00630e75dd122baf13382beb5f391c02fc3bca0e2829ea7e03c3cfd4c32423c9'


def last_app_file():
    config_home = Path(os.environ.get('XDG_CONFIG_HOME') or (Path.home() / '.config'))
    return config_home / 'ruffle-air' / 'last-app.txt'


def load_last_descriptor():
    path = last_app_file()
    if not path.is_file():
        return None
    saved = path.read_text(encoding='utf-8').strip()
    if not saved:
        return None
    candidate = Path(saved)
    return candidate if candidate.is_file() else None


def save_last_descriptor(descriptor):
    path = last_app_file()
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(str(descriptor) + '\n', encoding='utf-8')


def pick_descriptor():
    zenity = shutil.which('zenity')
    if zenity:
        result = subprocess.run(
            [zenity, '--file-selection', '--title=Select AIR application.xml',
             '--file-filter=AIR descriptor (application.xml *.xml) | application.xml *.xml'],
            capture_output=True, text=True,
        )
        if result.returncode == 0 and result.stdout.strip():
            return Path(result.stdout.strip())
        raise ValueError('No AIR descriptor selected.')
    kdialog = shutil.which('kdialog')
    if kdialog:
        result = subprocess.run(
            [kdialog, '--getopenfilename', str(Path.home()),
             'application.xml *.xml | AIR descriptor'],
            capture_output=True, text=True,
        )
        if result.returncode == 0 and result.stdout.strip():
            return Path(result.stdout.strip())
        raise ValueError('No AIR descriptor selected.')
    try:
        import tkinter as tk
        from tkinter import filedialog
        root = tk.Tk()
        root.withdraw()
        selected = filedialog.askopenfilename(
            title='Select AIR application.xml',
            filetypes=[('AIR descriptor', 'application.xml *.xml'), ('All files', '*.*')],
        )
        root.destroy()
        if selected:
            return Path(selected)
        raise ValueError('No AIR descriptor selected.')
    except ImportError as error:
        raise ValueError('Pass an AIR application.xml path or install zenity/kdialog.') from error


def resolve_descriptor(descriptor):
    descriptor = descriptor.resolve(strict=True)
    if descriptor.is_dir():
        for candidate in (descriptor / 'META-INF/AIR/application.xml', descriptor / 'application.xml'):
            if candidate.is_file():
                return candidate.resolve(strict=True)
        raise ValueError(f'No application.xml found in {descriptor}.')
    return descriptor


def descriptor_options(descriptor):
    descriptor = resolve_descriptor(descriptor)
    app = ET.parse(descriptor).getroot()
    if not app.tag.startswith('{' + AIR_NAMESPACE) or not app.tag.endswith('}application'):
        raise ValueError('Expected an AIR application descriptor.')
    root = descriptor.parent
    if root.name == 'AIR' and root.parent.name == 'META-INF':
        root = root.parent.parent
    content = (app.findtext('{*}initialWindow/{*}content') or '').strip()
    if not content:
        raise ValueError('The AIR descriptor has no initial window content.')
    movie = (root / content).resolve(strict=True)
    if not movie.is_relative_to(root) or not movie.is_file():
        raise ValueError('The SWF must be an existing file inside the application directory.')
    with movie.open('rb') as stream:
        header = stream.read(8)
    if len(header) != 8 or header[:3] not in (b'CWS', b'FWS', b'ZWS'):
        raise ValueError('The AIR descriptor must point to a SWF file.')
    options = []
    for key in ('width', 'height'):
        value = app.findtext('{*}initialWindow/{*}' + key)
        if value is not None:
            size = int(value)
            if not 1 <= size <= 8192:
                raise ValueError(f'Unsupported window {key}: {value}.')
            options.extend(['--' + key, str(size)])
    if app.findtext('{*}id') == 'net.fishao.game' and app.findtext('{*}versionNumber') == '2.14.1':
        with movie.open('rb') as stream:
            if hashlib.file_digest(stream, 'sha256').hexdigest() == FISHAO_2_14_1_SWF:
                options.extend(['--hide-root-symbol', '8190', '--local-hit-test-overlay', 'lakeCells'])
    return movie, options


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('descriptor', nargs='?', type=Path,
                        help='AIR application descriptor XML (or app directory); remembered after first launch')
    parser.add_argument('--pick', action='store_true', help='prompt to pick a new AIR application.xml')
    parser.add_argument('--binary', type=Path, help='a locally built ruffle_desktop executable')
    parser.add_argument('--quality', choices=['low', 'medium', 'high'], default='high',
                        help='initial rendering quality (default: high)')
    parser.add_argument('--graphics', choices=['vulkan', 'gl'], help='preferred graphics backend')
    parser.add_argument('--power', choices=['low', 'high'], help='preferred GPU power profile')
    parser.add_argument('--ask-network', action='store_true', help='prompt before allowing TCP/WebSocket connections')
    parser.add_argument('--offline', action='store_true', help='disable network access and keep app state in memory')
    parser.add_argument('--check', action='store_true', help='validate the descriptor and executable without launching')
    args = parser.parse_args()
    try:
        descriptor = args.descriptor
        if args.pick or descriptor is None:
            descriptor = None if args.pick else load_last_descriptor()
            if descriptor is None:
                descriptor = pick_descriptor()
        descriptor = resolve_descriptor(descriptor)
        movie, descriptor_args = descriptor_options(descriptor)
        binary = args.binary
        if binary is None:
            for candidate in (
                ROOT / 'target/dist/ruffle_desktop',
                ROOT / 'target/release/ruffle_desktop',
                ROOT / 'target/debug/ruffle_desktop',
            ):
                if candidate.is_file():
                    binary = candidate
                    break
            else:
                binary = ROOT / 'target/dist/ruffle_desktop'
        binary = binary.resolve(strict=True)
        if not binary.is_file() or not os.access(binary, os.X_OK):
            raise ValueError(f'Invalid runtime executable: {binary}')
        print(f'AIR runtime: {binary}\nApplication: {movie}', flush=True)
        if args.check:
            return 0
        if not args.offline:
            save_last_descriptor(descriptor)
        command = [str(binary), '--player-runtime', 'air', '--gamemode', 'off',
                   '--quality', args.quality, *descriptor_args]
        if args.graphics:
            command.extend(['--graphics', args.graphics])
        if args.power:
            command.extend(['--power', args.power])
        if args.offline:
            unshare = shutil.which('unshare')
            if unshare is None:
                raise ValueError('Offline mode needs Linux unshare.')
            with tempfile.TemporaryDirectory(prefix='ruffle-air-') as state:
                options = ['--storage', 'memory', '--tcp-connections', 'deny', '--open-url-mode', 'deny',
                           '--filesystem-access-mode', 'deny', '--config', state + '/config',
                           '--cache-directory', state + '/cache', '--save-directory', state + '/save']
                return subprocess.run([unshare, '-Urn', '--', *command, *options, str(movie)]).returncode
        tcp_mode = 'ask' if args.ask_network else 'allow'
        os.execv(binary, [*command, '--tcp-connections', tcp_mode, str(movie)])
    except (OSError, ValueError, ET.ParseError) as error:
        print(f'Launch AIR: {error}', file=sys.stderr)
        return 1
    return 0


if __name__ == '__main__':
    sys.exit(main())
