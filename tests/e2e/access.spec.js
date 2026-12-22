// For whoever uses only the keyboard, listens to the page or has an old tab open: what must hold for both kinds of account.
// Labels that differ between the two, or may be reworded, are reached through the field or action they belong to.
const { test: anyone, testMe, expect, isMock, seed, email } = require('./fixtures');

const BOTH = [
  { kind: 'a business', test: anyone, who: {}, title: 'Salt & Ember Catering' },
  { kind: 'a person', test: testMe, who: { kind: 'individual', persona: 'founder' }, title: 'Your finds, Kagiso' },
];
const OTHER = 'This browser is signed in to another account now, so we’ve opened that one.';
const BAD_LINK = 'That doesn’t look like a web address. Try something like example.com.';
const FULL = 'That’s the most we can keep. Remove one to add another.';

const h1 = (page) => page.getByRole('heading', { level: 1 });
const cards = (page) => page.locator('.card');
const action = (where, name) => where.locator(`[data-action=${name}]`);
const said = (page) => page.locator('#announcer');
const press = async (target, key = 'Enter') => { await target.focus(); await target.press(key); };
// What was sent to change something, from now on.
const sent = (page) => { const list = []; page.on('request', (r) => { if (r.method() !== 'GET') list.push(`${r.method()} ${new URL(r.url()).pathname}`); }); return list; };

for (const { kind, test, who, title } of BOTH) {
  test.describe(kind, () => {
    test.beforeEach(async ({ request }) => { test.skip(!(await isMock(request)), 'needs the mock'); });

    for (const reducedMotion of ['no-preference', 'reduce']) {
      test(`"Not for me" with the keyboard: Undo is next, then the page goes on where it was (motion: ${reducedMotion})`, async ({ page }) => {
        await page.emulateMedia({ reducedMotion });
        await seed(page, 'dashboard', who);
        await page.goto('/');
        const third = cards(page).nth(2), undo = page.getByRole('button', { name: 'Undo' });
        const [gone, next] = [await third.getAttribute('data-id'), await cards(page).nth(3).getAttribute('data-id')];

        await press(action(third, 'dismiss'));
        await expect(undo).toBeFocused();
        await expect(third).toHaveAttribute('data-id', next);
        await expect(said(page)).toHaveText('Removed. We’ll show fewer like this.');
        await undo.press('Enter');
        await expect(third).toHaveAttribute('data-id', gone);
        await expect(action(third, 'save')).toBeFocused();
        await expect(action(third, 'save')).toBeInViewport({ ratio: 1 });

        // Whoever doesn't want it back goes on with the card that took its place, and the message leaves.
        await expect(page.locator('.toast')).toHaveCount(0);
        await press(action(third, 'dismiss'));
        await expect(undo).toBeFocused();
        await undo.press('Tab');
        await expect(third.locator('.card-title a')).toBeFocused();
        await expect(third).toHaveAttribute('data-id', next);
        await expect(third.locator('.card-title a')).toBeInViewport({ ratio: 1 });
        await expect(page.locator('.toast')).toHaveCount(0);
      });
    }

    test('"Not for me" with the mouse at the edge of the window: nothing moves, and Undo isn’t in the way', async ({ page }) => {
      await seed(page, 'dashboard', who);
      await page.goto('/');
      await expect(cards(page).first()).toBeVisible();
      const at = () => page.evaluate(() => scrollY), n = await cards(page).count();
      const x = action(cards(page).nth(4), 'dismiss'), id = await cards(page).nth(4).getAttribute('data-id');
      await x.evaluate((e) => scrollBy({ top: e.getBoundingClientRect().bottom - innerHeight - 10, behavior: 'instant' }));
      const before = await at(), r = await x.boundingBox();
      expect(before).toBeGreaterThan(0);

      await page.mouse.click(r.x + r.width / 2, r.y + 8); // click() would scroll it into view first
      await expect(cards(page)).toHaveCount(n - 1);
      await expect(page.getByRole('button', { name: 'Undo' })).not.toBeFocused();
      expect(await at()).toBe(before);
      await page.getByRole('button', { name: 'Undo' }).click();
      await expect(cards(page).nth(4)).toHaveAttribute('data-id', id);
      expect(await at()).toBe(before);
    });

    test('every button on a card says which one it is about, and a click on its tip isn’t a click on it', async ({ page }) => {
      await seed(page, 'dashboard', who);
      await page.goto('/');
      const card = cards(page).nth(1), find = (await card.locator('.card-title a').innerText()).trim();
      const names = await card.getByRole('button').evaluateAll((all) => all.map((b) => b.getAttribute('aria-label')));
      expect(names).toHaveLength(5);
      for (const name of names) expect(name.endsWith(`: ${find}`), name).toBe(true);
      await action(card, 'save').click();
      await expect(action(card, 'save')).toHaveAccessibleName(`Saved: ${find}`);

      const x = action(card, 'dismiss'), out = sent(page), n = await cards(page).count();
      await expect(async () => {
        // The tip is above the button, and a click on a page that was still loading can leave that at the top edge.
        await x.evaluate((e) => e.scrollIntoView({ block: 'center', behavior: 'instant' }));
        await x.hover();
        const r = await x.boundingBox();
        await page.mouse.move(r.x + r.width / 2, r.y - 16, { steps: 8 }); // on the tip, which stays
        expect(await x.evaluate((e) => getComputedStyle(e, '::after').content)).toContain('Not for me');
      }).toPass({ timeout: 15_000 });
      await page.mouse.down();
      await page.mouse.up();
      await action(card, 'save').click(); // this one counts
      await expect(action(card, 'save')).toHaveAccessibleName(`Save: ${find}`);
      expect(out).toHaveLength(1);
      await expect(cards(page)).toHaveCount(n);
    });

    test('Enter on a tick, a choice or a switch does what Space does, and sends nothing', async ({ page }) => {
      const out = sent(page);
      await page.goto(who.kind ? '/signup/me' : '/signup');
      await press(page.getByRole('radio', { name: who.kind ? 'For a business' : 'For me' }));
      await expect(page).toHaveURL(who.kind ? /\/signup$/ : /\/signup\/me$/);

      await seed(page, 'review', who);
      await page.goto('/');
      const box = page.locator('[name=seeking]').nth(1), was = await box.isChecked();
      await press(box);
      await expect(box).toBeChecked({ checked: !was });
      await box.press('Enter');
      await expect(box).toBeChecked({ checked: was });
      const choice = page.locator('[name=stage]:not(:checked)').first(), value = await choice.getAttribute('value');
      await press(choice);
      await expect(page.locator(`[name=stage][value="${value}"]`)).toBeChecked();
      if (who.kind) {
        const sw = page.locator('[name=facts_on]');
        await press(sw);
        await expect(sw).toBeChecked();
        await press(page.locator('[name=facts]').first());
        await expect(page.locator('[name=facts]').first()).toBeChecked();
      }
      await expect(h1(page)).toHaveText('Does this look right?');
      expect(out).toEqual([]);

      await seed(page, 'dashboard', who);
      await page.goto('/settings');
      const often = page.getByRole('radiogroup', { name: /^How often / });
      await press(often.getByRole('radio', { name: 'Every day' }));
      await expect(often.getByRole('radio', { name: 'Every day' })).toBeChecked();
      await expect.poll(() => out).toEqual(['PUT /api/settings']);
    });

    test('a problem in the field someone is in is spoken; one further up takes them there, and is read once', async ({ page }) => {
      await page.goto(who.kind ? '/signup/me' : '/signup');
      const name = page.locator(who.kind ? '[name=first_name]' : '[name=business_name]'), pw = page.getByLabel('Password', { exact: true });
      await name.fill('Kagiso');
      if (who.kind) await page.locator('textarea').fill('A booking app for clinics');
      else await page.getByLabel('Website').fill('saltandember.example');
      await page.locator('[name=email]').fill(email('spoken'));
      await pw.fill('short');
      await pw.press('Enter');
      await expect(page.getByRole('alert')).toHaveText('Use at least 8 characters for your password.');
      await expect(pw).toBeFocused();
      await expect(pw).toHaveAccessibleDescription(/ Use at least 8 characters for your password\.$/);
      await expect(pw).toHaveAttribute('aria-invalid', 'true');

      await page.getByRole('button', { name: 'Create account' }).click();
      await expect(pw).toBeFocused();
      await expect(page.locator('.field-error')).toHaveCount(1);
      await expect(page.getByRole('alert')).toHaveCount(0); // it comes with the field
    });

    test('a link that isn’t one, or one too many, stays in its field with the reason, and the form waits', async ({ page }) => {
      await seed(page, 'review', who);
      await page.goto('/');
      const out = sent(page), more = page.locator('.pf-form details'), links = page.locator('[data-field=links]');
      const open = (yes) => more.evaluate((d, to) => { d.open = to; }, yes);
      const input = links.locator('input'), tags = links.locator('.tag'), send = page.locator('.pf-form [type=submit]');
      await expect(send).toBeVisible();
      const problem = page.locator('.field-error'), had = await tags.count();
      await open(true);
      await input.fill('not a link');
      await input.press('Enter');
      await expect(page.getByRole('alert')).toHaveText(BAD_LINK);
      await expect(input).toHaveValue('not a link');
      await expect(input).toHaveAttribute('aria-invalid', 'true');
      await expect(input).toHaveAccessibleDescription(new RegExp(`${BAD_LINK}$`));

      await open(false);
      await expect(input).toBeHidden();
      await send.click();
      await expect(input).toBeFocused(); // opened again
      await expect(problem).toHaveText([BAD_LINK]);
      expect(out).toEqual([]);

      // Good ones are kept and said, up to ten. The next one waits until there is room.
      await input.fill('one.example');
      await input.press('Enter');
      await expect(problem).toHaveCount(0);
      await expect(said(page)).toHaveText('Added: https://one.example.');
      await input.fill([...Array(9 - had).keys()].map((i) => `site${i}.example`).join(', '));
      await input.press('Enter');
      await expect(tags).toHaveCount(10);
      await expect(problem).toHaveCount(0);
      await input.fill('eleven.example');
      await input.press('Enter');
      await expect(page.getByRole('alert')).toHaveText(FULL);
      await expect(input).toHaveValue('eleven.example');
      await send.click();
      await expect(input).toBeFocused();
      expect(out).toEqual([]);
      await tags.last().getByRole('button').click();
      await expect(said(page)).toHaveText(/^Removed: https:\/\/site\d\.example\.$/);
      await expect(problem).toHaveCount(0);
      await send.click();
      await expect.poll(() => out).toContain('PUT /api/profile');
      const { profile } = await (await page.request.get('/api/me')).json();
      expect(profile.links).toHaveLength(10);
      expect(profile.links.at(-1)).toBe('https://eleven.example');
    });

    test('messages are inside the dialog that is open, and on the page again after it', async ({ page }) => {
      // For one of the two a slow computer: the page hears late that a dialog has closed.
      if (who.kind) await page.addInitScript(() => addEventListener('close', (e) => {
        if (!e.isTrusted) return;
        e.stopImmediatePropagation();
        setTimeout(() => e.target.dispatchEvent(new Event('close')), 300);
      }, true));
      await seed(page, 'dashboard', { ...who, password: 'correct horse' });
      await page.goto('/settings');
      const drawer = page.getByRole('dialog', { name: 'Settings' }), change = drawer.getByRole('button', { name: 'Change password' });
      const now = drawer.getByLabel('Current password', { exact: true });
      await expect(page).toHaveTitle('Settings · Prospect');
      await press(change.first());
      await expect(now).toBeFocused();
      await now.fill('wrong');
      await drawer.getByLabel('New password', { exact: true }).fill('a longer password');
      await now.press('Enter');
      await expect(drawer.getByRole('alert')).toHaveText(/current password/i);
      await now.fill('correct horse');
      await now.press('Enter');
      await expect(drawer.locator('#toasts')).toContainText('Password changed.');
      await expect(drawer.locator('#announcer')).toHaveText(/^Password changed\./);
      await expect(change.first()).toBeFocused();

      // One dialog on top of another: the messages are in the upper one, then in the lower one again.
      await drawer.getByRole('button', { name: /^Edit (your|business) profile$/ }).click();
      const editor = page.locator('dialog.modal');
      await expect(editor.locator('#announcer')).toHaveCount(1);
      await expect(page).toHaveTitle(/^(Your|Business) profile · Prospect$/);
      await editor.locator('[type=submit]').click();
      await expect(page.locator('dialog')).toHaveCount(0);
      await expect(page.locator('body > #toasts .toast').last()).toHaveText(/^Saved\./);
      await expect(page.locator('body > #announcer')).toHaveText(/^Saved\./);
      await expect(page).toHaveTitle(/^(Finds|Opportunities) · Prospect$/);
    });

    test('an old tab never touches the account that is signed in now, and opens it', async ({ page, playwright, baseURL }) => {
      const password = 'correct horse', first = email('first'), second = email('second');
      const people = who.kind ? { kind: 'individual', persona: 'retired' } : who;
      // What each account holds, asked with a cookie of its own.
      const holds = async (mail) => {
        const own = await playwright.request.newContext({ baseURL });
        expect((await own.post('/api/auth/login', { data: { email: mail, password } })).status()).toBe(200);
        const [finds, me] = [await (await own.get('/api/opportunities')).json(), await (await own.get('/api/me')).json()];
        await own.dispose();
        return { counts: finds.counts, profile: me.profile, frequency: me.settings.frequency };
      };
      // In another tab someone signs out and in again as someone else. The first tab doesn't know.
      const swap = async (state = 'dashboard') => {
        await seed(page, state, { ...who, email: first, password });
        await page.goto('/');
        await expect(cards(page).first()).toBeVisible();
        const tab = await page.context().newPage();
        await seed(tab, 'dashboard', { ...people, email: second, password });
        await tab.close();
        return [await holds(first), await holds(second)];
      };
      const nothingHappened = async (before) => {
        await expect(page.locator('#toasts')).toHaveText(OTHER);
        await expect(said(page)).toHaveText(OTHER);
        await expect(page.locator('dialog')).toHaveCount(0);
        await expect(h1(page)).toHaveText(who.kind ? 'Your finds, Saroj' : title);
        expect([await holds(first), await holds(second)]).toEqual(before);
      };

      let before = await swap();
      await action(cards(page).first(), 'save').click();
      await nothingHappened(before);

      before = await swap();
      await page.getByRole('button', { name: 'Settings and account' }).click();
      await page.getByRole('button', { name: /^Delete (my|business) account$/ }).first().click();
      await page.getByLabel('Your password', { exact: true }).fill(password); // the same for both, as it may be in one house
      await page.keyboard.press('Enter');
      await nothingHappened(before);

      if (who.kind) { // the file would be the other one's
        before = await swap();
        await page.getByRole('button', { name: 'Settings and account' }).click();
        const link = page.getByRole('link', { name: 'Download everything we hold' }), file = await link.getAttribute('href');
        await link.click();
        await nothingHappened(before);
        expect((await page.request.get(file)).status()).toBe(409);
      }

      // Without a click as well: the tab was waiting for a search.
      await swap('refreshing');
      await expect(page.locator('#toasts')).toHaveText(OTHER, { timeout: 30_000 });
      await expect(h1(page)).toHaveText(who.kind ? 'Your finds, Saroj' : title);
    });
  });
}

testMe('no announcement, label or title gives away what someone ticked', async ({ page, request }) => {
  testMe.skip(!(await isMock(request)), 'needs the mock');
  const TICKS = /under 35|youth|60 or older|older person|senior|\bwom[ae]n|african|coloured|indian|bbee|equity|under-represented|disabilit|township|rural|lower income|household income|R350/i;
  await page.addInitScript(() => { // everything a screen reader is told without asking, and every title
    window.told = [];
    const note = (text) => { if (text) window.told.push(text); };
    addEventListener('DOMContentLoaded', () => new MutationObserver((all) => {
      for (const { target, addedNodes } of all) {
        const el = target.nodeType === 1 ? target : target.parentElement;
        if (el && el.closest('title')) note(document.title);
        for (const live of [el && el.closest('[aria-live], [role=status], [role=alert]'), ...[...addedNodes].flatMap((n) => (n.matches ? [n, ...n.querySelectorAll('*')] : [])).filter((n) => n.matches('[role=alert]'))]) if (live) note(live.textContent);
      }
    }).observe(document, { childList: true, characterData: true, subtree: true }));
  });
  // Names that nobody sees. A card's own buttons may repeat its title, which is there to read, and nothing else.
  const hidden = () => page.evaluate(() => [...document.querySelectorAll('[aria-label], [title], [data-tip], [alt], [aria-description]')].flatMap((e) => {
    const card = e.closest('.card'), shown = card && card.querySelector('.card-title').textContent.trim();
    return ['aria-label', 'title', 'data-tip', 'alt', 'aria-description'].map((a) => e.getAttribute(a)).filter(Boolean).map((t) => (shown ? t.replace(shown, '') : t));
  }));
  const told = () => page.evaluate(() => window.told.join('\n'));
  const quiet = async () => { expect(await hidden()).not.toEqual([]); expect((await hidden()).join('\n')).not.toMatch(TICKS); expect(await told()).not.toMatch(TICKS); };

  await seed(page, 'review', { kind: 'individual', persona: 'founder' });
  await page.goto('/');
  await press(page.locator('[name=facts_on]'));
  const groups = page.locator('[name=facts]');
  await expect(groups).toHaveCount(7);
  for (let i = 0; i < 7; i++) await press(groups.nth(i), i % 2 ? 'Enter' : 'Space');
  await expect(page.locator('[name=facts]:checked')).toHaveCount(7);
  await page.locator('[data-field=links] input').evaluate((e) => { e.closest('details').open = true; });
  await quiet();

  await page.locator('.pf-form [type=submit]').click();
  await expect(cards(page).first()).toBeVisible({ timeout: 60_000 });
  await expect(said(page)).toHaveText(/\d/);
  const { profile } = await (await page.request.get('/api/me')).json();
  expect(profile.facts).toHaveLength(7);
  await quiet();
  // What the ticks brought in is on the page like any other find, and can be kept or sent away without a word about why.
  const forThem = cards(page).filter({ hasText: /youth/i }).first();
  await press(action(forThem, 'save'));
  await expect(action(forThem, 'save')).toBeFocused();
  await press(action(forThem, 'dismiss'));
  await expect(page.getByRole('button', { name: 'Undo' })).toBeFocused();
  await expect(said(page)).toHaveText(/^Removed\./);
  await quiet();
  for (const tab of await page.getByRole('tab').all()) { await tab.click(); await quiet(); }
  await page.goto('/settings');
  await page.getByRole('button', { name: 'Edit your profile' }).click();
  await expect(page.locator('dialog [name=facts]:checked')).toHaveCount(7);
  await quiet();
  expect(await told()).toContain('Your profile · Prospect');
});
