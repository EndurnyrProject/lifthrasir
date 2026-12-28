/** Run the generated web_store.js test module from a same-origin fixture server. */
import { chromium } from 'playwright-core';
const browser = await chromium.launch({executablePath: process.env.BROWSER});
try {
    const context = await browser.newContext();
    const first = await context.newPage();
    const second = await context.newPage();
    const run = (page, phase) => page.evaluate(async phase => {
        const test = await import('./web_store.js');
        await test.default();
        await test.quota_does_not_fake_readiness(phase);
    }, phase);
    await first.goto(process.argv[2]);
    await second.goto(process.argv[2]);
    await run(first, 'pin');
    await run(second, 'contend');
    await first.close();
    await second.reload();
    await run(second, 'reload');
    console.log('quota_does_not_fake_readiness passed:', browser.version());
} finally {
    await browser.close();
}
