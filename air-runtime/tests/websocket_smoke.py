#!/usr/bin/env python3
"""Exercise the AVM2 WebSocket classes against a local echo server."""

import argparse
import asyncio
from http import HTTPStatus
import json
import os
from pathlib import Path
import re
import shutil
import ssl
import subprocess
import tempfile

from websockets.asyncio.server import serve

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = Path(__file__).with_name('WebSocketSmoke.as')


def compile_swf(work, target):
    playerglobals = sorted(target.glob('build/ruffle_core-*/out/playerglobal_import.abc'),
                           key=lambda path: path.stat().st_mtime, reverse=True)
    if not playerglobals:
        raise RuntimeError(f'No built playerglobal_import.abc under {target}.')
    fixture = work / FIXTURE.name
    shutil.copyfile(FIXTURE, fixture)
    subprocess.run(['java', '-jar', str(ROOT / 'tools/asc/asc.jar'), '-AS3',
                    '-import', str(playerglobals[0]), '-swf', 'WebSocketSmoke,320,200,30',
                    str(fixture)], cwd=work, check=True)
    movie = fixture.with_suffix('.swf')
    data = movie.read_bytes()
    if data[:3] not in (b'FWS', b'CWS'):
        raise RuntimeError('ASC did not produce the expected AVM2 SWF.')
    # ASC emits an older SWF header. This synthetic fixture targets AIR 51.
    movie.write_bytes(data[:3] + bytes([51]) + data[4:])
    return movie


async def echo(connection):
    for _ in range(2):
        payload = await connection.recv()
        await connection.send(payload)
    await connection.close(code=4001, reason='fixture complete')


def create_test_certificate(work):
    cert = work / 'loopback.pem'
    key = work / 'loopback.key'
    subprocess.run(['openssl', 'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '1',
                    '-subj', '/CN=Ruffle WebSocket loopback fixture',
                    '-addext', 'subjectAltName=IP:127.0.0.1',
                    '-keyout', str(key), '-out', str(cert)], check=True,
                   capture_output=True)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(cert, key)
    return context, cert


async def exercise(binary, movie, work, env):
    opened = 0
    requested_catalogs = set()

    async def counted_echo(connection):
        nonlocal opened
        opened += 1
        await echo(connection)

    async def serve_catalog(connection, request):
        match = re.fullmatch(r'/data/(\d+)\.json', request.path)
        if match:
            catalog = int(match[1])
            requested_catalogs.add(catalog)
            await asyncio.sleep(catalog % 3 / 100)
            return connection.respond(HTTPStatus.OK, json.dumps({'id': catalog}))
        return None

    context, cert = create_test_certificate(work)
    async with (serve(counted_echo, '127.0.0.1', 0, subprotocols=['air-test'], process_request=serve_catalog) as plain,
                serve(counted_echo, '127.0.0.1', 0, subprotocols=['air-test'], ssl=context) as tls):
        plain_port = plain.sockets[0].getsockname()[1]
        tls_port = tls.sockets[0].getsockname()[1]
        for launch_index, (mode, scheme, port, marker) in enumerate((
            ('echo', 'ws', plain_port, b'WEBSOCKET_SMOKE_ECHO_OK'),
            ('denied', 'ws', plain_port, b'WEBSOCKET_SMOKE_DENIED_OK'),
            ('trusted', 'wss', tls_port, b'WEBSOCKET_SMOKE_ECHO_OK'),
            ('untrusted', 'wss', tls_port, b'WEBSOCKET_SMOKE_CERTIFICATE_OK'),
        )):
            extra_args = [] if mode == 'denied' else ['--socket-allow', f'127.0.0.1:{port}']
            child_env = dict(env, SSL_CERT_FILE=str(cert)) if mode == 'trusted' else env
            process = await asyncio.create_subprocess_exec(
                str(binary), '--player-runtime', 'air', '--tcp-connections', 'deny',
                '--local-hit-test-overlay', 'lakeCells',
                '--gamemode', 'off', '--storage', 'disk', '--config', str(work / 'config'),
                '--cache-directory', str(work / 'cache'), '--save-directory', str(work / 'save'),
                '-P', f'port={port}', '-P', f'mode={mode}', '-P', f'scheme={scheme}',
                '-P', f'launchIndex={launch_index}',
                *extra_args, str(movie), stdout=asyncio.subprocess.PIPE,
                stderr=asyncio.subprocess.STDOUT, env=child_env,
            )
            output = []
            try:
                async with asyncio.timeout(25):
                    async for line in process.stdout:
                        output.append(line)
                        if marker in line:
                            break
                    else:
                        raise RuntimeError(f'Player exited before {marker.decode()}.')
            except (TimeoutError, RuntimeError) as error:
                raise RuntimeError(b''.join(output).decode(errors='replace')) from error
            finally:
                if process.returncode is None:
                    process.terminate()
                await process.wait()
            print(f'{scheme} ({mode}): {marker.decode()}')
    if opened != 2:
        raise RuntimeError(f'Expected two accepted connections, got {opened}.')
    if requested_catalogs != set(range(12)):
        raise RuntimeError(f'Expected the 12 catalog requests, got {sorted(requested_catalogs)}.')
    print('12 concurrent URLLoader requests, virtual application storage, and SharedObject '
          'persistence from a hidden install directory passed.')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/debug/ruffle_desktop')
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix='air-websocket-test-') as name:
        work = Path(name)
        install = work / '.air-app'
        install.mkdir()
        movie = compile_swf(install, binary.parent)
        env = os.environ.copy()
        env.update(RUST_LOG='warn,avm_trace=info', LIBGL_ALWAYS_SOFTWARE='1')
        env.pop('WAYLAND_DISPLAY', None)
        with subprocess.Popen(['Xvfb', '-displayfd', '1', '-screen', '0', '800x600x24', '-nolisten', 'tcp'],
                              stdout=subprocess.PIPE, text=True) as display:
            try:
                number = display.stdout.readline().strip()
                if not number.isdigit():
                    raise RuntimeError('Xvfb did not start.')
                env['DISPLAY'] = f':{number}'
                asyncio.run(exercise(binary, movie, work, env))
            finally:
                display.terminate()


if __name__ == '__main__':
    main()
