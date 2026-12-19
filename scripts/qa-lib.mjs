import puppeteer from 'puppeteer-core';
import fs from 'node:fs';

export const CHROME = '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
export const ROOT = '/Users/chenzhen/PhanthyWork/2026-12-15-18-09-12';
export const SHOTS = `${ROOT}/screenshots`;


export async function launch(width = 1220, height = 800) {
  const browser = await puppeteer.launch({
    executablePath: CHROME,
    headless: 'new',
    args: ['--disable-gpu', '--hide-scrollbars', '--no-first-run', '--no-default-browser-check', `--window-size=${width},${height}`],
    defaultViewport: { width, height, deviceScaleFactor: 1 },
  });
  const page = await browser.newPage();
  const logs = [];
  page.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') logs.push(`[${m.type()}] ${m.text()}`); });
  page.on('pageerror', (e) => logs.push(`[pageerror] ${e.message}`));
  await page.goto('http://localhost:1420/scripts/mock.html', { waitUntil: 'networkidle0' });
  await page.waitForSelector('#app', { visible: true });
  await sleep(500);
  return { browser, page, logs };
}

export async function shot(page, name) {
  fs.mkdirSync(SHOTS, { recursive: true });
  await page.screenshot({ path: `${SHOTS}/${name}.png` });
  console.log('shot', name);
}

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
