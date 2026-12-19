import puppeteer from 'puppeteer-core';
import { sleep, CHROME, SHOTS } from './qa-lib.mjs';
import fs from 'node:fs';
fs.mkdirSync(SHOTS, { recursive: true });
const archive = encodeURIComponent('/Users/chenzhen/Downloads/项目资料备份.zip');
const browser = await puppeteer.launch({ executablePath: CHROME, headless: 'new', args: ['--disable-gpu','--hide-scrollbars','--no-first-run'], defaultViewport: { width: 1080, height: 700, deviceScaleFactor: 1 } });
const page = await browser.newPage();
const logs = [];
page.on('console', m => { if (m.type() === 'error' || m.type() === 'warning') logs.push(`[${m.type()}] ${m.text()}`); });
page.on('pageerror', e => logs.push(`[pageerror] ${e.message}`));
await page.goto(`http://localhost:1420/scripts/mock.html?view=archive&archive=${archive}`, { waitUntil: 'networkidle0' });
await page.waitForSelector('#archive-shell:not([hidden])');
await sleep(800);
// navigate tree
await page.click('[data-tree-toggle="源代码"]');
await sleep(180);
await page.click('.tree-row[data-tree-dir="源代码/src"]');
await sleep(300);
await page.screenshot({ path: `${SHOTS}/v3-archive-src.png` });
console.log('rows:', await page.$$eval('#ac-file-list .row', els => els.map(e => e.dataset.path || '..')));
// preview
await page.click('#ac-file-list .row[data-path="源代码/src/main.rs"]');
await sleep(120);
await page.click('#actb-preview');
await page.waitForSelector('.modal .preview-body', { timeout: 5000 });
await sleep(250);
await page.keyboard.press('Escape');
await sleep(300);
// settings from more menu
await page.click('#actb-more');
await sleep(180);
await page.evaluate(() => { [...document.querySelectorAll('#context-menu .menu-item')].find(b => b.textContent.includes('设置'))?.click(); });
await sleep(250);
// close
await page.click('#actb-close');
await sleep(250);
const acts = await page.evaluate(() => window.__mockActions.map(a => a.cmd));
console.log('settings cmd:', acts.includes('open_settings_window'), '| close cmd:', acts.includes('plugin:window|close'));
console.log('logs', logs);
await browser.close();
