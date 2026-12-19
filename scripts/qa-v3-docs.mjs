import puppeteer from 'puppeteer-core';
import { CHROME, SHOTS, sleep } from './qa-lib.mjs';
import fs from 'node:fs';
fs.mkdirSync(SHOTS, { recursive: true });
const newPage = async (browser, w, h) => {
  const page = await browser.newPage();
  await page.setViewport({ width: w, height: h, deviceScaleFactor: 1 });
  const logs = [];
  page.on('console', m => { if (m.type() === 'error' || m.type() === 'warning') logs.push(`[${m.type()}] ${m.text()}`); });
  page.on('pageerror', e => logs.push(`[pageerror] ${e.message}`));
  return { page, logs };
};
const launch = () => puppeteer.launch({ executablePath: CHROME, headless: 'new', args: ['--disable-gpu','--hide-scrollbars','--no-first-run'], defaultViewport: null });
const archive = encodeURIComponent('/Users/chenzhen/Downloads/项目资料备份.zip');
const browser = await launch();
// 1) Settings window
{
  const { page, logs } = await newPage(browser, 560, 760);
  await page.goto('http://localhost:1420/scripts/mock.html', { waitUntil: 'networkidle0' });
  await page.waitForSelector('#settings-shell:not([hidden])');
  await sleep(450);
  await page.screenshot({ path: `${SHOTS}/d-settings.png` });
  console.log('settings logs', logs);
  await page.close();
}
// 2) Archive light: root, tree nav, preview, new dialog
{
  const { page, logs } = await newPage(browser, 1080, 700);
  await page.goto(`http://localhost:1420/scripts/mock.html?view=archive&archive=${archive}`, { waitUntil: 'networkidle0' });
  await page.waitForSelector('#archive-shell:not([hidden])');
  await sleep(850);
  await page.screenshot({ path: `${SHOTS}/d-archive.png` });
  // tree nav
  await page.click('[data-tree-toggle="源代码"]');
  await sleep(180);
  await page.click('.tree-row[data-tree-dir="源代码/src"]');
  await sleep(300);
  await page.screenshot({ path: `${SHOTS}/d-tree.png` });
  // preview
  await page.click('#ac-file-list .row[data-path="源代码/src/main.rs"]');
  await sleep(120);
  await page.keyboard.press('Space');
  await page.waitForSelector('.modal .preview-body', { timeout: 5000 });
  await sleep(350);
  await page.screenshot({ path: `${SHOTS}/d-preview.png` });
  await page.keyboard.press('Escape');
  await sleep(350);
  // new archive dialog
  await page.click('#actb-new');
  await page.waitForSelector('.modal');
  await sleep(250);
  await page.click('#na-add-folders');
  await sleep(650);
  await page.screenshot({ path: `${SHOTS}/d-new.png` });
  await page.keyboard.press('Escape');
  await sleep(300);
  console.log('archive logs', logs);
  await page.close();
}
// 3) Archive dark
{
  const { page, logs } = await newPage(browser, 1080, 700);
  await page.emulateMediaFeatures([{ name: 'prefers-color-scheme', value: 'dark' }]);
  await page.goto(`http://localhost:1420/scripts/mock.html?view=archive&archive=${archive}`, { waitUntil: 'networkidle0' });
  await page.waitForSelector('#archive-shell:not([hidden])');
  await sleep(850);
  await page.screenshot({ path: `${SHOTS}/d-archive-dark.png` });
  console.log('dark logs', logs);
  await page.close();
}
// 4) Settings dark
{
  const { page, logs } = await newPage(browser, 560, 760);
  await page.emulateMediaFeatures([{ name: 'prefers-color-scheme', value: 'dark' }]);
  await page.goto('http://localhost:1420/scripts/mock.html', { waitUntil: 'networkidle0' });
  await page.waitForSelector('#settings-shell:not([hidden])');
  await sleep(450);
  await page.screenshot({ path: `${SHOTS}/d-settings-dark.png` });
  console.log('settings dark logs', logs);
  await page.close();
}
await browser.close();
