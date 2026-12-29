/** Publish a local pak with a persistent, development-only signing identity. */
import {execFileSync} from 'node:child_process';
import {generateKeyPairSync} from 'node:crypto';
import {existsSync, mkdirSync, statSync, writeFileSync} from 'node:fs';

const pak = process.env.LIFTHRASIR_PAK || 'assets/lifthrasir.pak';
const root = '.dev/distribution';
const seed = '.dev/publisher.seed';
const pub = '.dev/publisher.pub';
if (!existsSync(pak)) throw new Error(`Build ${pak} first. See docs/development.md.`);

mkdirSync('.dev/tls', {recursive: true, mode: 0o700});
if (!existsSync(seed) && !existsSync(pub) && !existsSync(`${root}/latest.json`)) {
    const {privateKey} = generateKeyPairSync('ed25519');
    const {d, x} = privateKey.export({format: 'jwk'});
    writeFileSync(seed, Buffer.from(d, 'base64url'), {flag: 'wx', mode: 0o600});
    writeFileSync(pub, Buffer.from(x, 'base64url'), {flag: 'wx'});
}
if (![seed, pub].every(path => existsSync(path) && statSync(path).size === 32)) {
    throw new Error('Restore the original .dev/publisher.seed and .dev/publisher.pub before publishing.');
}

const cert = '.dev/tls/localhost.pem';
const key = '.dev/tls/localhost-key.pem';
if (!existsSync(cert) || !existsSync(key)) {
    execFileSync('mkcert', ['-cert-file', cert, '-key-file', key, 'localhost'], {stdio: 'inherit'});
}

execFileSync('cargo', [
    'run', '--locked', '-p', 'grf-utils', '--', 'publish',
    '--pak', pak, '--root', root, '--policy', 'dev/assets/policy.toml',
    '--channel', 'dev', '--sequence', String(Date.now()), '--lifetime', '604800', '--key', seed,
], {stdio: 'inherit'});
console.log(`Start with docker compose up -d. Use https://localhost:8443/ (channel dev) and ${pub}.`);
