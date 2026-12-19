import { launch, shot, sleep } from './qa-lib.mjs';
const ROOT = '/Users/chenzhen/PhanthyWork/2026-12-15-18-09-12';
// Settings window
{
  const browser = await (await import('puppeteer-core')).default.launch({ executablePath: '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', headless: 'new', args: ['--disable-gpu','--hide-scrollbars','--no-first-run'], defaultViewport: { width: 560, height: 760, deviceScaleFactor: 1 } });
  const page = await browser.newPage();
  const logs = [];
  page.on('console', m => { if (m.type() === 'error' || m.type() === 'warning') logs.push(`[${m.type()}] ${m.text()}`); });
  page.on('pageerror', e => logs.push(`[pageerror] ${e.message}`));
  await page.goto('http://localhost:1420/scripts/mock.html', { waitUntil: 'networkidle0' });
  await page.waitForSelector('#settings-shell:not([hidden])');
  await sleep(500);
  await page.screenshot({ path: `${ROOT}/screenshots/v3-settings.png` });
  console.log('settings content:', (await page.$eval('#settings-content', e => e.innerText)).slice(0, 150).replace(/\n/g, ' | '));
  console.log('settings logs', logs);
  await browser.close();
}
// Archive window
{
  const p = encodeURIComponent('/Users/chenzhen/Downloads/项目资料备份.zip');
  const browser = await (await import('puppeteer-core')).default.launch({ executablePath: '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', headless: 'new', args: ['--disable-gpu','--hide-scrollbars','--no-first-run'], defaultViewport: { width: 1080, height: 700, deviceScaleFactor: 1 } });
  const page = await browser.newPage();
  const logs = [];
  page.on('console', m => { if (m.type() === 'error' || m.type() === 'warning') logs.push(`[${m.type()}] ${m.text()}`); });
  page.on('pageerror', e => logs.push(`[pageerror] ${e.message}`));
  await page.goto(`http://localhost:1420/scripts/mock.html?view=archive&archive=${p}`, { waitUntil: 'networkidle0' });
  await page.waitForSelector('#archive-shell:not([hidden])');
  await sleep(900);
  await page.screenshot({ path: `${ROOT}/screenshots/v3-archive.png` });
  console.log('archive title:', await page.$eval('#ac-title-name', e => e.textContent), '| rows:', await page.$$eval('#ac-file-list .row', els => els.length));
  console.log('archive logs', logs);
  await browser.close();
}
