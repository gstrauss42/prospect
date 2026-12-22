// A person against the REAL server (scripts/e2e.sh): one account from sign-up to its deletion, and then what left the
// server meanwhile. The mock of the services we pay for keeps every request it got, and it plants what must never get
// out: searches that name his project or him, and a page of his with private details on it.
// Skipped against the dev mock, like real.spec.js.
const fs = require('fs');
const path = require('path');
const { testMe: test, expect, email, isMock, signUpMe, KAGISO } = require('./fixtures');

test.beforeEach(async ({ request }) => {
  test.skip(await isMock(request), 'real-server suite');
});

const h1 = (page) => page.getByRole('heading', { level: 1 });

test('one person from sign-up to a saved find and a deleted account, and nothing private left the server', async ({ page, request }) => {
  test.slow();
  const started = Date.now() / 1000, mail = email('kagiso');
  const { password } = await signUpMe(page, { ...KAGISO, mail });

  // The draft: what he wrote and what his page says, his town included, and nothing that wasn't his to give.
  await expect(h1(page)).toHaveText('Does this look right?', { timeout: 90_000 });
  await expect(page.getByLabel('First name')).toHaveValue('Kagiso');
  await expect(page.getByLabel('Where are you based?')).toHaveValue(/Randburg/);
  await expect(page.getByLabel('What you’re working on, or what would help')).toHaveValue(KAGISO.about);
  await expect(page.getByRole('region', { name: 'What we’ll search with' }).getByRole('link').first()).toHaveAttribute('href', /^https:\/\/(www\.)?clinicqueue\.example/);
  await expect(page.getByRole('switch', { name: 'Include what’s only open to certain groups' })).not.toBeChecked();
  await page.getByRole('button', { name: 'Looks right, start looking' }).click();

  // The first search: finds that lead somewhere, and a guide beside them.
  await expect(h1(page)).toHaveText('Looking for what’s open to you, Kagiso.');
  await expect(page.locator('.card').first()).toBeVisible({ timeout: 90_000 });
  await expect(h1(page)).toHaveText('Your finds, Kagiso');
  for (const link of await page.getByRole('link', { name: /^Open the page: / }).all()) await expect(link).toHaveAttribute('href', /^https?:\/\//);
  const guide = (await (await page.request.get('/api/me')).json()).guide;
  expect(guide.people.length + guide.claims.length + guide.dates.length).toBeGreaterThan(0);
  for (const [tab, name] of [['people', 'Who can help'], ['claims', 'Worth claiming'], ['dates', 'Key dates']]) {
    await page.getByRole('tab', { name }).click();
    await expect(page.getByRole('heading', { level: 2, name })).toBeVisible();
    await expect(page.locator('.icard').getByRole('link', { name: /^Open the page: / })).toHaveCount(guide[tab].length);
    await expect(page.locator('.intel-head')).toContainText('Checked');
  }
  await page.getByRole('tab', { name: 'Finds' }).click();

  // Saved on the server, among the key dates when it closes on one, and in what he can download.
  const first = page.locator('.card').first(), title = (await first.locator('.card-title').innerText()).trim();
  await first.getByRole('button', { name: /^Save:/ }).click();
  await expect(first.getByRole('button', { name: /^Saved:/ })).toBeVisible();
  await expect.poll(async () => (await (await page.request.get('/api/opportunities?view=saved')).json()).items.length).toBe(1);
  await page.goto('/saved');
  await expect(page.locator('.card-title')).toHaveText([title]);
  const [saved] = (await (await page.request.get('/api/opportunities?view=saved')).json()).items;
  await page.goto('/?tab=dates');
  await expect(page.locator('.tl-item', { hasText: title }).getByText('Saved', { exact: true })).toHaveCount(saved.deadline ? 1 : 0);
  await page.goto('/settings');
  const drawer = page.getByRole('dialog', { name: 'Settings' });
  const [file] = await Promise.all([page.waitForEvent('download'), drawer.getByRole('link', { name: 'Download everything we hold' }).click()]);
  expect(file.suggestedFilename()).toBe('prospect-my-data.json');
  const held = JSON.parse(fs.readFileSync(await file.path(), 'utf8'));
  expect(held.account).toMatchObject({ email: mail, first_name: 'Kagiso' });
  expect(held.finds.filter((f) => f.status === 'saved').map((f) => f.title)).toEqual([title]);
  expect(held.emails.map((e) => e.subject)).toContain('Welcome to Prospect, Kagiso');

  await drawer.getByRole('button', { name: 'Delete my account' }).click();
  await drawer.getByLabel('Your password', { exact: true }).fill(password);
  await page.keyboard.press('Enter');
  await expect(page.locator('.notice')).toHaveText('Your account and everything in it has been deleted.');
  expect((await page.request.get('/api/me')).status()).toBe(401);
  expect((await page.request.post('/api/auth/login', { data: { email: mail, password } })).status()).toBe(401);

  // What went out. Other tests run at the same time, so this holds for every person in them.
  const log = (await (await request.get(`${process.env.MOCK_URL}/_log`)).json()).filter((e) => e.at >= started);
  const naming = /kagiso|saroj|thandeka|zinhle|clinic ?queue/i;
  const searches = log.filter((e) => e.path === '/v1/tools/search').map((e) => JSON.parse(e.body).query);
  expect(searches.length).toBeGreaterThan(0);
  expect.soft(searches.filter((q) => naming.test(q) || q.includes('@')), 'searches that name someone').toEqual([]);
  // The prompts after the draft are made from the profile without anything that names him, project and link included.
  const prompts = log.filter((e) => e.path.includes('/chat/completions') && e.body.includes('The person:') && !e.body.includes('Their words:'));
  expect(prompts.length).toBeGreaterThan(0);
  expect.soft(prompts.filter((e) => naming.test(e.body)).map((e) => `${e.stage}: …${e.body.slice(Math.max(0, e.body.search(naming) - 60), e.body.search(naming) + 60)}…`), 'prompts that name someone').toEqual([]);
  // His address goes to the service that sends our email, and to nobody else.
  expect.soft(log.filter((e) => e.body.includes(mail.split('@')[0]) && !e.path.startsWith('/mailgun')).map((e) => e.path), 'requests with his email address').toEqual([]);
});

test('the lists behind the form are the same as the dev mock’s', async ({ request }) => {
  const meta = await (await request.get('/api/meta')).json();
  expect(meta.individual).toEqual(JSON.parse(fs.readFileSync(path.join(__dirname, '../../web/dev/individual.json'), 'utf8')));
});
