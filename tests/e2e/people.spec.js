// A person's account from end to end: Kagiso, who builds an app at night, and Saroj, a retired teacher. Runs against
// the mock by default (see the config). Tests that use no /__mock/ control run on the real server too.
const fs = require('fs');
const { test: anyone, testMe: test, expect, email, isMock, seed, signUp, signUpMe, KAGISO, SAROJ } = require('./fixtures');

const QUESTION = 'What are you working on, or what would help?';
const ONLY_FOR = 'Include what’s only open to certain groups';
const PHONE = { width: 360, height: 740 };

// One of the two people, in a given state (mock only).
const as = (page, persona, state, extra = {}) => seed(page, state, { kind: 'individual', persona, ...extra });
// What a place on the screen says to whoever looks at it. Hidden text doesn't count.
const says = async (where, ...texts) => { for (const t of texts) await expect(where).toContainText(t, { useInnerText: true, ignoreCase: true }); };
const radio = (page, name) => page.getByRole('radio', { name, exact: true });
const h1 = (page) => page.getByRole('heading', { level: 1 });
const me = async (page) => (await page.request.get('/api/me')).json();
// What someone gets who has asked their browser for larger text.
const textSize = (page, percent) => page.evaluate((s) => { document.documentElement.style.fontSize = s; }, `${percent}%`);
// The first screen after signing up. A quick server can have the draft ready before the page asks.
const drafting = (first) => new RegExp(`^(Getting to know you, ${first}\\.|Does this look right\\?)$`);

// A dialog or a tag that has just appeared is drawn a little smaller than it is, so measure once it has come to rest.
const settled = (page) => page.evaluate(() => Promise.all([...document.querySelectorAll('.tag, dialog[open] .dialog-box')].filter((e) => e.checkVisibility()).flatMap((e) => e.getAnimations()).map((a) => a.finished)).then(() => {}));
// What anyone would call broken: a page or dialog that scrolls sideways, text that is cut off or runs off the side, and
// something to fill in or press that a screen reader can't name.
const broken = (page) => settled(page).then(() => page.evaluate(() => {
  const out = [];
  const name = (e) => `${e.tagName.toLowerCase()}.${e.getAttribute('class') || ''} “${e.textContent.trim().slice(0, 40)}”`;
  for (const box of [document.documentElement, ...document.querySelectorAll('dialog[open] .dialog-body')]) {
    if (box.scrollWidth > box.clientWidth) out.push(`scrolls sideways by ${box.scrollWidth - box.clientWidth}: ${name(box)}`);
  }
  for (const e of document.querySelectorAll('#app *, dialog *')) {
    if (![...e.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim())) continue;
    if (!e.checkVisibility({ visibilityProperty: true }) || e.closest('.sr-only, .board, .tabs, .chips, svg')) continue;
    const r = e.getBoundingClientRect(), clips = getComputedStyle(e).overflowX !== 'visible';
    if (clips && e.scrollWidth > e.clientWidth + 1) out.push(`cut off: ${name(e)}`);
    if (r.width && (r.right > innerWidth + 1 || r.left < -1)) out.push(`off the side: ${name(e)}`);
  }
  for (const e of document.querySelectorAll('#app :is(input, textarea, button, a, fieldset), dialog :is(input, textarea, button, a, fieldset)')) {
    const named = e.matches('fieldset') ? e.querySelector('legend') : e.getAttribute('aria-label') || (e.matches('input, textarea') ? e.labels.length : e.textContent.trim());
    if (!named && e.checkVisibility({ visibilityProperty: true })) out.push(`has no name: ${name(e)}`);
  }
  return out;
}));

test.describe('signing up', () => {
  test('the page has a side for each kind, keeps what was typed, and Back leaves it', async ({ page }) => {
    const brand = page.locator('.auth-brand');
    await page.goto('/');
    await says(brand, 'Find what’s worth acting on, while it’s still open.', 'For a business: customers, partners', 'For you: grants, work, bursaries and money to claim.');
    await expect(page.getByRole('link', { name: 'Create an account for yourself' })).toBeVisible();
    await page.getByRole('link', { name: 'Create an account for a business' }).click();

    await expect(page).toHaveURL(/\/signup$/);
    await expect(page.getByRole('group', { name: 'Who is this account for?' }).getByRole('radio')).toHaveCount(2);
    await expect(radio(page, 'For a business')).toBeChecked();
    await says(page.locator('.auth-form'), 'Your business name and website are all we need. We research the rest.', 'Just an idea, or looking for yourself? Choose “For me”.');
    await says(brand, 'Prospect your market.');
    await page.getByLabel('Work email').fill('kagiso@mail.example');
    await page.getByLabel('Password', { exact: true }).fill('correct horse battery');

    await radio(page, 'For me').check();
    await expect(page).toHaveURL(/\/signup\/me$/);
    await expect(radio(page, 'For me')).toBeFocused();
    await says(page.locator('.auth-form'), 'Starting something, looking for work, studying, or sorting things out at home: tell us, and we’ll find what’s open to you.',
      'You need to be 18 or older. Younger? Ask a parent or guardian to sign up and look for you.');
    await says(brand, 'Find what’s open to you, before it closes.', 'We never look you up by name.');
    await expect(page.getByLabel('Email', { exact: true })).toHaveValue('kagiso@mail.example');
    await expect(page.getByLabel('Password', { exact: true })).toHaveValue('correct horse battery');
    await expect(page.locator('input[type=password]')).toHaveCount(1);
    for (const gone of ['Business name', 'Website', 'Anything that helps us research']) await expect(page.getByLabel(gone)).toHaveCount(0);
    await expect(page.getByText('Choose “For me”')).toBeHidden();
    // Every line around the question belongs to it, and none of them is a placeholder.
    const question = page.getByLabel(QUESTION);
    await expect(question).toHaveAccessibleDescription(/^“A booking app for clinics.*varsity” A line or two is plenty\..*never search for your name\.$/);
    expect(await question.getAttribute('placeholder')).toBeNull();
    await question.fill('A booking app for clinics');

    const opener = page.getByRole('button', { name: 'What we do with this' });
    await opener.click();
    const notice = page.getByRole('dialog', { name: 'What we do with this' });
    await expect(notice.locator('dt')).toHaveText(['What you write', 'Links you give us', 'Your name and email', 'Groups you belong to', 'Your background photo', 'How long we keep it', 'Changing your mind', 'If we get it wrong']);
    await says(notice, 'without your name or email address', 'We never search for your name.', 'Some of them, never race or disability, also add a general search.', 'for 30 days if you never finish setting it up');
    await expect(notice.getByRole('link', { name: 'inforegulator.org.za' })).toHaveAttribute('href', 'https://inforegulator.org.za/');
    expect(await notice.evaluate((d) => d.contains(document.activeElement))).toBe(true);
    await page.keyboard.press('Escape');
    await expect(notice).toHaveCount(0);
    await expect(opener).toBeFocused();

    await page.goBack();
    await expect(page.getByRole('heading', { name: 'Welcome back' })).toBeVisible();
    await expect(page).toHaveURL(/\/$/);
    // Whoever only had a look at another screen finds it all still there, except the password.
    for (let look = 0; look < 2; look += 1) {
      await page.goForward();
      await expect(question).toHaveValue('A booking app for clinics');
      await expect(page.getByLabel('Email', { exact: true })).toHaveValue('kagiso@mail.example');
      await expect(page.getByLabel('Password', { exact: true })).toHaveValue('');
      await page.goBack();
      await expect(page.getByRole('heading', { name: 'Welcome back' })).toBeVisible();
    }
  });

  test('with the keyboard alone', async ({ page }) => {
    await page.goto('/signup/me');
    await expect(h1(page)).toBeFocused();
    const { keyboard } = page;
    await keyboard.press('Tab');
    await expect(radio(page, 'For me')).toBeFocused();
    await keyboard.press('ArrowLeft');
    await expect(radio(page, 'For a business')).toBeFocused();
    await expect(page).toHaveURL(/\/signup$/);
    await keyboard.press('ArrowRight');
    await expect(radio(page, 'For me')).toBeFocused();
    await expect(radio(page, 'For me')).toBeChecked();
    for (const [label, text] of [['First name', KAGISO.first], [QUESTION, KAGISO.about], ['Email', email('keys')], ['Password', 'correct horse battery']]) {
      await keyboard.press('Tab');
      await expect(page.getByLabel(label, { exact: true })).toBeFocused();
      await keyboard.type(text);
    }
    for (const name of ['Show password', 'Create account', 'What we do with this']) {
      await keyboard.press('Tab');
      await expect(page.getByRole('button', { name })).toBeFocused();
    }
    await keyboard.press('Enter');
    await expect(page.getByRole('dialog')).toBeVisible();
    await keyboard.press('Escape');
    await expect(page.locator('dialog')).toHaveCount(0); // gone altogether: the page gives the focus back in the same breath
    await expect(page.getByRole('button', { name: 'What we do with this' })).toBeFocused();
    await keyboard.press('Shift+Tab');
    await keyboard.press('Enter');
    await expect(h1(page)).toHaveText(drafting('Kagiso'));
    await expect(h1(page)).toBeFocused();
  });

  test('every problem shows once, next to its field, and nothing that was pasted is cut', async ({ page }) => {
    const good = { 'First name': 'Kagiso', [QUESTION]: KAGISO.about, Email: email('msg'), Password: 'correct horse battery' };
    const NAME = /^Just your first name: up to 40 characters, no numbers, dots or web addresses\.$/;
    await page.goto('/signup/me');
    for (const [label, text] of Object.entries(good)) await page.getByLabel(label, { exact: true }).fill(text);
    const submit = page.getByRole('button', { name: 'Create account' });
    const refused = async (label, message) => {
      await submit.click();
      const field = page.getByLabel(label, { exact: true });
      await expect(page.locator('.field-error')).toHaveText([message]);
      await expect(field).toHaveAttribute('aria-invalid', 'true');
      await expect(field).toBeFocused();
      const said = await page.locator('.field-error').innerText();
      await expect(field).toHaveAccessibleDescription(new RegExp(said.trim().replace(/[.?]/g, '\\$&') + '$'));
    };
    for (const [label, text, message] of [
      ['First name', '', /^Enter your first name\.$/],
      ['First name', 'Kagiso 2', NAME],
      ['First name', 'www.kagiso', NAME],
      [QUESTION, '   ', /^Tell us what you.re working on or what would help\. One line is enough\.$/],
      [QUESTION, 'x'.repeat(1600), /^That.s 600 characters over\. Keep the main points\.$/],
      ['Email', 'kagiso@', /^Enter a valid email address\.$/],
      ['Password', 'short', /^Use at least 8 characters for your password\.$/],
    ]) {
      const field = page.getByLabel(label, { exact: true });
      await field.fill(text);
      await refused(label, message);
      await expect(field).toHaveValue(text);
      await field.fill(good[label]);
    }
    // The count appears near the limit, and says so without a word being lost.
    const question = page.getByLabel(QUESTION);
    await question.fill('é'.repeat(799));
    await expect(page.getByText(/of 1.000 characters/)).toHaveCount(0);
    await question.fill('é'.repeat(850));
    await expect(page.getByText(/^850 of 1.000 characters$/)).toBeVisible();
    await expect(question).toHaveAccessibleDescription(/850 of 1.000 characters/);
    await question.fill(good[QUESTION]);
    // An address that is taken, and a kind nobody offers.
    const body = { kind: 'individual', first_name: 'Anne-Marie O’Brien', about: 'Help with varsity fees', email: good.Email, password: good.Password };
    const taken = await page.request.post('/api/auth/signup', { data: body });
    expect(taken.status(), await taken.text()).toBe(201);
    await refused('Email', /^That email already has an account\. Sign in, or use a different email for this one\.$/);
    const r = await page.request.post('/api/auth/signup', { data: { ...body, kind: 'robot', email: email('robot') } });
    expect(r.status()).toBe(422);
    expect((await r.json()).error).toMatchObject({ field: 'kind', message: 'Choose who this account is for.' });
  });

  test('Saroj, on a phone: sign up → draft → her town → first search → her page', async ({ page }) => {
    await page.setViewportSize(PHONE);
    await signUpMe(page, SAROJ);
    await expect(h1(page)).toHaveText(drafting('Saroj'));
    await expect(h1(page)).toHaveText('Does this look right?', { timeout: 60_000 });
    // Her words name no town and no link, so nothing is guessed, and nothing scolds.
    const place = page.getByLabel('Where are you based?'), brief = page.getByRole('region', { name: 'What we’ll search with' });
    await expect(place).toHaveValue('');
    await says(brief, 'Add your town, so we only show what’s open to you there');
    await brief.getByRole('button', { name: 'Add your town' }).click();
    await expect(place).toBeFocused();
    await expect(brief).not.toContainText('We also read');
    await expect(page.getByLabel('What you’re working on, or what would help')).toHaveValue(SAROJ.about);
    const go = page.getByRole('button', { name: 'Looks right, start looking' });
    await go.click();
    await expect(page.locator('.field-error')).toHaveText(/^Add your town or city and country, so we only show what.s open to you there\.$/);
    await expect(place).toBeFocused();
    await place.fill('Pietermaritzburg, South Africa');
    await says(brief, 'Pietermaritzburg, South Africa');
    await textSize(page, 130);
    await go.click();
    await expect(h1(page)).toHaveText('Looking for what’s open to you, Saroj.');
    await expect(page.locator('.feed')).toContainText('Your page is ready', { timeout: 60_000 });
    await expect(page.locator('.card').first()).toBeVisible();
    await expect(page.locator('#announcer')).toHaveText(/^\d+ finds? for you\. Your page is ready\.$/);
    await expect(h1(page)).toHaveText('Your finds, Saroj');
    await expect(h1(page)).toBeFocused();
    // The first find is in view without scrolling, with large text as well.
    await expect(page.locator('.card-title').first()).toBeInViewport({ ratio: 1 });
    await textSize(page, 100);
    const tabs = (await page.getByRole('tab').allInnerTexts()).map((t) => t.replace(/\d+/g, '').trim());
    expect(tabs).toEqual(['Finds', 'Who can help', 'Worth claiming', 'Key dates']);
    await expect(page.locator('.hero-summary')).toHaveText(/^\d+ finds? for you/);
    expect(await broken(page)).toEqual([]);
  });
});

// Every screen and state, for both of them, on a desktop and on a small phone.
const WHO = {
  founder: { ...KAGISO, label: 'Clinic Software', brief: ['Engineer building a booking app for clinics', 'Randburg, South Africa', 'Grants & backers, Programmes, Free tools'], more: 'Healthcare, Java, English, clinicqueue.example',
    left: 3, counts: ['Finds12', 'Who can help6', 'Worth claiming4', 'Key dates4'], steer: 'e.g. More grants, fewer competitions',
    people: ['Funds, programmes, mentors and first customers who are there all year. Checked 2 hours ago.', '6 places to go, in the order we’d approach them', 'The rest make more sense once you’re further along.'],
    claims: ['Free trademark clinic', 'For founders who haven’t registered a trademark.', 'Book online. Bring your name and logo.', 'Tax relief for small companies'],
    dates: ['Provisional tax: second payment', 'in 66 days', 'Rule change', 'Not announced yet', 'Last time it opened on 13 July 2026'],
    tell: 'Tell us more about what you’re working on, or refresh your guide to look again.' },
  retired: { ...SAROJ, label: 'Pietermaritzburg', brief: ['Retired maths teacher who still tutors', 'Add your town, so we only show what’s open to you there', 'Study & bursaries, Money to claim, Home & energy, Health & care, Community'], more: /^Gardening, choir, maths teaching/,
    left: 4, counts: ['Finds12', 'Who can help4', 'Worth claiming2', 'Key dates3'], steer: 'e.g. More bursaries, close to home',
    people: ['Offices, groups and services you can go back to. Checked 2 hours ago.', '4 places that can help, in the order we’d try them', 'The rest are good to know about.'],
    claims: ['Medicine delivery', 'For patients of the public clinics.', 'Ask at the clinic’s pharmacy window.'],
    dates: ['Clinic Week', 'Happens', 'in 14 days', 'Rates rebate closes', 'Closes', 'Last time it opened on 16 September 2026'],
    tell: 'Tell us more about what would help, or refresh your guide to look again.' },
};
test.describe('every screen and state', () => {
  for (const [persona, who] of Object.entries(WHO)) for (const viewport of [{ width: 1440, height: 900 }, PHONE]) {
    test(`${who.first} at ${viewport.width} px`, async ({ page, request }) => {
      test.skip(!(await isMock(request)), 'needs the mock');
      await page.setViewportSize(viewport);
      const phone = viewport === PHONE, founder = persona === 'founder';
      const app = page.locator('#app'), sheet = page.locator('.sheet');
      const open = async (state, path, ready, extra) => {
        await as(page, persona, state, extra);
        await page.goto(path);
        await expect(page.locator(ready).first()).toBeVisible();
      };
      const whole = async (where) => expect(await broken(page), where).toEqual([]);

      await open('researching', '/', '.feed li');
      await expect(h1(page)).toHaveText(`Getting to know you, ${who.first}.`);
      await says(app, 'Drafting your profile', 'Reading what you wrote', ...(founder ? ['Reading clinicqueue.example'] : []), 'Drafting your profile for you to check', 'Usually under a minute. We only start searching once you’ve checked it.');
      await expect(page.locator('.appbar').getByRole('button')).toHaveText(['Settings', 'Sign out']);
      await whole('drafting');

      await open('review', '/', '.pf-form');
      await expect(h1(page)).toHaveText('Does this look right?');
      await says(app, 'We drafted this from what you gave us. Change anything, then we’ll start looking.', 'You can change all of this later.', 'Wrong address, or wrong kind of account? Start again.');
      const brief = page.getByRole('region', { name: 'What we’ll search with' });
      await expect(brief.locator('dt')).toHaveText(['You', 'Near', 'Looking for']);
      await expect(brief.locator('dd')).toHaveText(who.brief);
      await expect(brief.locator('.note-foot')).toHaveText(founder ? ['We also read clinicqueue.example (4 pages)'] : []);
      await expect(page.locator('.research-note, .confidence')).toHaveCount(1);
      await expect(page.locator('.pf-section h2')).toHaveText(['About you', 'What to look for', 'Only open to certain groups', 'In your words']);
      // Closed, "More details" says what is in it, links included.
      await expect(page.locator('details summary .hint')).toHaveText(who.more);
      await expect(page.getByLabel('Topics you care about')).toBeHidden();
      await expect(page.getByLabel('What you’re working on, or what would help')).toHaveValue(who.about);
      await expect(page.getByRole('group', { name: 'Which apply to you' })).toBeHidden();
      await whole('review');

      await open('review_failed', '/', '.pf-form');
      await expect(h1(page)).toHaveText('Tell us about you');
      await says(app, 'Fill in the essentials and we’ll take it from there.');
      await expect(page.getByRole('alert')).toHaveText('We couldn’t finish drafting your profile. What you wrote is still here, further down. Try again');
      await expect(app).not.toContainText('We drafted this');
      await expect(page.locator('.research-note')).toHaveCount(0);
      await expect(page.locator('.pf-form [type=submit]')).toHaveText('Start looking');
      await expect(page.getByLabel('What you’re working on, or what would help')).toHaveValue(who.about);
      await whole('review after a failed draft');

      await open('loading', '/', '.feed li');
      await expect(h1(page)).toHaveText(`Looking for what’s open to you, ${who.first}.`);
      await says(app, 'Searching now', 'This usually takes a minute or two. You can close this tab: your page will be here when you sign in again.');
      await whole('first search');

      await open('dashboard', '/', '.card');
      await expect(h1(page)).toHaveText(`Your finds, ${who.first}`);
      await expect(page.locator('.hero-summary')).toHaveText('12 finds for you · updated 2 hours ago · we look again in 5 days');
      await says(app, who.label, 'Look again', `We left out ${who.left} things that are only open to certain groups. Choose which apply to you`, 'Prospect points you to public sources; it doesn’t give financial, legal, tax, medical or immigration advice.', 'If a page asks for money up front, close it.');
      await expect(page.getByRole('tab')).toHaveText(who.counts);
      await expect(page.getByText('than pad the page')).toHaveCount(0);
      await whole('finds');

      await page.getByRole('button', { name: 'Steer' }).click();
      await expect(page.getByLabel('What should we look for, or skip?')).toHaveAttribute('placeholder', who.steer);
      await whole('steer');
      await page.getByRole('button', { name: /^Saved/ }).click();
      await expect(page).toHaveURL(/\/saved$/);
      await says(sheet, 'Nothing saved yet', 'Tap the bookmark on anything you want to come back to. It stays here until you remove it.');
      await expect(page.getByText('We left out')).toHaveCount(0);

      // A tab further along the row than a phone is wide is still in full view once it's chosen.
      for (const [tab, name] of [['people', 'Who can help'], ['claims', 'Worth claiming'], ['dates', 'Key dates']]) {
        await page.goto(`/?tab=${tab}`);
        await expect(page.getByRole('tab', { name })).toHaveAttribute('aria-selected', 'true');
        await expect(page.getByRole('tab', { name })).toBeInViewport({ ratio: 1 });
        await expect(page.getByRole('heading', { level: 2, name })).toBeVisible();
        await says(sheet, 'Refresh guide', ...(phone && tab === 'people' ? who.people.slice(0, 1) : who[tab]));
        await expect(sheet.getByText(`We left out ${who.left} things that are only open to certain groups.`)).toHaveCount(tab === 'claims' ? 1 : 0);
        await whole(name);
        if (tab !== 'people') continue;
        await expect(page.locator('.bullseye')).toBeVisible({ visible: !phone });
        await expect(page.getByText('Where to start')).toBeVisible({ visible: !phone });
        await expect(page.locator('.intel-head').getByText('Start with the ones marked Now.')).toBeVisible({ visible: phone });
      }

      await page.goto('/settings');
      const drawer = page.getByRole('dialog', { name: 'Settings' });
      await expect(drawer.locator('.set-title')).toHaveText(['How often we look', 'Email', 'Your page', 'Your data', 'Account']);
      await says(drawer, 'How often should we look for new finds?', 'We look again in 5 days.', 'Email me new finds', 'A short note when something new turns up. The subject never says what.', 'Edit your profile', 'Find a new background photo', 'Download everything we hold', 'What we do with it', who.first, 'Change password', 'Sign out', 'Delete my account');
      await whole('settings');
      await drawer.getByRole('button', { name: 'Edit your profile' }).click();
      const editor = page.getByRole('dialog', { name: 'Your profile' });
      await says(editor, 'What you told us, in your own words. Keep it up to date: it steers every search.', 'Saving starts a fresh search if anything important changed.', 'Save changes');
      expect(await editor.getByText('Have a deck? Paste the words from its summary page.').count()).toBe(founder ? 1 : 0);
      await expect(editor.getByRole('button', { name: 'Start again' })).toHaveCount(0);
      await whole('editor');

      await open('refreshing', '/', '.refresh-bar');
      await says(page.locator('.refresh-bar'), 'Looking');
      await expect(page.getByRole('button', { name: 'Looking…' })).toBeDisabled();
      await whole('looking again');
      await page.getByRole('tab', { name: 'Who can help' }).click();
      await expect(page.getByRole('button', { name: 'Refresh guide' })).toBeDisabled();

      await open('empty', '/', '.state');
      await says(sheet, 'Nothing worth your time this round', 'Widening what you’re looking for usually helps. Your “Who can help” and “Worth claiming” tabs don’t depend on deadlines, so start there.', 'Edit your profile', 'Look again', `We left out ${who.left} things`);
      await whole('no finds');

      await open('failed', '/', '.state');
      await expect(page.locator('.hero-summary')).toHaveText('Your first search didn’t finish');
      await says(page.locator('.state'), 'This search didn’t finish', 'Everything on your page is safe.', 'Your guide is ready, though. Start with “Who can help”.', 'Try again');
      await whole('failed search');
      await page.getByRole('button', { name: '“Who can help”' }).click();
      await expect(page).toHaveURL(/tab=people$/);

      for (const [state, words] of [['guide_building', ['Building your guide', 'It shows here when this search finishes, usually in a minute or two.']], ['guide_failed', ['We couldn’t build your guide this time', 'Something went wrong on our side. Try again and we’ll check the official pages.', 'Try again']]]) {
        await open(state, '/?tab=people', '.state');
        for (const name of ['Who can help', 'Worth claiming', 'Key dates']) {
          await page.getByRole('tab', { name }).click();
          await says(sheet, ...words);
          await expect(page.locator('.intel-head')).not.toContainText('Checked');
          await expect(page.getByRole('button', { name: /Refresh guide|Refreshing/ })).toHaveCount(0);
        }
        await whole(state);
      }

      await open('thin', '/', '.card');
      await expect(page.locator('.card')).toHaveCount(2);
      await says(sheet, 'These are the ones open right now that fit you well. We’d rather show you a few good ones than pad the page. Widen what we look for');
      await whole('few finds');

      await open('dashboard', '/?tab=people', '.state', { guide: 'empty' });
      await says(sheet, 'We haven’t found the right people yet', 'We only list who we can link to an official page.', who.tell);
      await page.getByRole('tab', { name: 'Worth claiming' }).click();
      await says(sheet, 'Nothing confirmed yet', 'We only list what an official page confirms. A lot of support is only open to certain groups, and we’ve left that out for now.', 'Choose which apply to you');
      await page.getByRole('tab', { name: 'Key dates' }).click();
      await says(sheet, 'No dates to watch yet', 'When something that matters to you opens, closes or falls due, it shows here in order. Save a find and its closing date joins in.');
    });
  }
});

test.describe('before the profile is confirmed', () => {
  test('a draft that failed can be tried again, until they fill the form in themselves', async ({ page, request }) => {
    test.skip(!(await isMock(request)), 'needs the mock');
    const again = page.getByRole('alert').getByRole('button', { name: 'Try again' });
    for (const [field, start] of [['Who are you, in a line?', () => as(page, 'retired', 'review_failed')], ['What does your business do?', () => seed(page, 'review_failed')]]) {
      await start();
      await page.goto('/');
      await page.getByLabel(field).fill('Tutoring');
      await expect(page.getByRole('alert')).toBeVisible();
      await expect(again).toHaveCount(0);
      await page.reload();
      await again.click();
      await expect(h1(page)).toHaveText('Does this look right?', { timeout: 60_000 });
      await expect(page.getByLabel(field)).not.toHaveValue('');
      await expect(page.getByRole('alert')).toHaveCount(0);
    }
  });
  test('start again, from a person’s draft and from a business’s', async ({ page }) => {
    const dialog = page.getByRole('dialog', { name: 'Start again?' });
    const startAgain = async (password) => {
      await page.getByRole('button', { name: 'Start again' }).click();
      await says(dialog, 'This deletes this account and everything in it. Then you can sign up again, for a business or for yourself.');
      await dialog.getByLabel('Your password', { exact: true }).fill('not my password');
      await dialog.getByRole('button', { name: 'Delete and start again' }).click();
      await expect(dialog.locator('.field-error')).toContainText(/password/i);
      expect((await page.request.get('/api/me')).status()).toBe(200);
      await dialog.getByLabel('Your password', { exact: true }).fill(password);
      await dialog.getByRole('button', { name: 'Delete and start again' }).click();
      await expect(page).toHaveURL(/\/signup\/me$/);
      await expect(h1(page)).toHaveText('Create your account');
      await expect(h1(page)).toBeFocused();
      expect((await page.request.get('/api/me')).status()).toBe(401);
      await expect(radio(page, 'For me')).toBeChecked();
    };
    const who = await signUpMe(page);
    await expect(h1(page)).toHaveText('Does this look right?', { timeout: 60_000 });
    await says(page.locator('.pf-form'), `We’ll write to ${who.mail}. Wrong address, or wrong kind of account? Start again.`);
    // What comes back is what they typed last, saved or not.
    await page.getByLabel('What you’re working on, or what would help').fill('A booking app for vets');
    await startAgain(who.password);
    await expect(page.getByLabel('Email', { exact: true })).toHaveValue(who.mail);
    await expect(page.getByLabel(QUESTION)).toHaveValue('A booking app for vets');
    await expect(page.getByLabel('First name')).toHaveValue('');
    await expect(page.getByLabel('Password', { exact: true })).toHaveValue('');
    // Kept in memory only.
    await page.reload();
    await expect(page.getByLabel('Email', { exact: true })).toHaveValue('');
    await expect(page.getByLabel(QUESTION)).toHaveValue('');

    const firm = await signUp(page, { mail: who.mail });
    await expect(page.locator('.appbar').getByRole('button')).toHaveText(['Start again', 'Sign out']);
    await startAgain(firm.password);
    await expect(page.getByLabel('Email', { exact: true })).toHaveValue(who.mail);
    await expect(page.getByLabel(QUESTION)).toHaveValue('');
  });

  test('settings over the draft, and an account deleted from the review', async ({ page, request }) => {
    test.skip(!(await isMock(request)), 'needs the mock');
    const { mail, password } = await signUpMe(page);
    await page.getByRole('button', { name: 'Settings' }).click();
    const drawer = page.getByRole('dialog', { name: 'Settings' });
    await expect(drawer.locator('.set-title')).toHaveText(['Your data', 'Account']);
    await says(drawer, 'Kagiso', mail);
    // The draft finishes behind it. Closing it lands on the new screen, not on a button that has gone.
    await expect(page.locator('#app h1')).toHaveText('Does this look right?');
    await expect(drawer).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(drawer).toHaveCount(0);
    await expect(h1(page)).toBeFocused();

    await page.goto('/settings');
    await expect(drawer).toBeVisible();
    const [file] = await Promise.all([page.waitForEvent('download'), drawer.getByRole('link', { name: 'Download everything we hold' }).click()]);
    expect(file.suggestedFilename()).toBe('prospect-my-data.json');
    const held = JSON.parse(fs.readFileSync(await file.path(), 'utf8'));
    expect(held.account).toMatchObject({ email: mail, first_name: 'Kagiso' });
    expect(held.profile.goals).toBe(KAGISO.about);
    const notice = page.getByRole('dialog', { name: 'What we do with this' });
    await drawer.getByRole('button', { name: 'What we do with it' }).click();
    await expect(notice).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(notice).toHaveCount(0);
    await expect(drawer.getByRole('button', { name: 'What we do with it' })).toBeFocused();

    const remove = drawer.getByRole('button', { name: 'Delete my account' });
    await remove.click();
    await says(drawer, 'This permanently deletes your account, your profile, your guide and everything we found for you. It can’t be undone.');
    await expect(drawer.getByLabel('Your password', { exact: true })).toBeFocused();
    await page.keyboard.type('not my password');
    await page.keyboard.press('Enter');
    await expect(drawer.getByLabel('Your password', { exact: true })).toHaveAttribute('aria-invalid', 'true');
    await drawer.getByLabel('Your password', { exact: true }).fill(password);
    await page.keyboard.press('Enter');
    await expect(h1(page)).toHaveText('Welcome back');
    await expect(page.locator('.notice')).toHaveText('Your account and everything in it has been deleted.');
    await expect(page.locator('html')).not.toHaveClass(/is-me|has-dialog/);
    expect((await page.request.post('/api/auth/login', { data: { email: mail, password } })).status()).toBe(401);
  });

  test('the form: a stage adds areas and never clears one, a project survives a change of stage, and what is sent', async ({ page, request }) => {
    test.skip(!(await isMock(request)), 'needs the mock');
    const areas = () => page.locator('[name=seeking]:checked').evaluateAll((list) => list.map((i) => i.value).sort());
    const pick = (name) => page.getByRole('group', { name: 'What best describes you right now?' }).getByRole('radio', { name, exact: true }).check();
    const note = page.getByRole('region', { name: 'What we’ll search with' }), brief = note.locator('dd');
    const project = page.getByLabel('Startup or project name'), said = page.locator('#announcer');
    await as(page, 'founder', 'review', { about: 'A booking app for clinics. clinicqueue.example github.example/kagiso-m linkedin.com/in/kagiso-m' });
    await page.goto('/');
    // What we read: a site with its pages counted, one page by its address, and one that needs a sign-in.
    await expect(note.getByRole('link')).toHaveText(['clinicqueue.example (4 pages)', 'github.example/kagiso-m']);
    await expect(note.getByRole('link').first()).toHaveAttribute('href', 'https://clinicqueue.example/');
    await says(note, 'We also read clinicqueue.example (4 pages) and github.example/kagiso-m', 'We couldn’t read linkedin.com. Sites that need a sign-in are closed to us, so add what matters from it in your own words below.');

    // The groups follow the drafted stage, and each explanation belongs to its chip and stays while that has focus.
    await expect(page.locator('[data-field=stage] .snap-k')).toHaveText(['Building something', 'Work, study and home']);
    await expect(page.locator('[data-field=seeking] .snap-k')).toHaveText(['For what you’re building', 'For work and study', 'For everyday life']);
    const grants = page.getByRole('checkbox', { name: 'Grants & backers' });
    await expect(grants).toHaveAccessibleDescription('Grants, competitions and investors for an idea or a young company');
    await grants.focus();
    await page.mouse.move(5, 5);
    await expect(page.locator('[data-field=seeking] .pick-hint')).toHaveText('Grants & backers: Grants, competitions and investors for an idea or a young company');

    expect(await areas()).toEqual(['backing', 'programmes', 'tools']);
    await pick('Working for myself');
    expect(await areas()).toEqual(['backing', 'claims', 'customers', 'programmes', 'tools', 'work']);
    await expect(said).toHaveText('Added: New customers, Jobs & side work, Money to claim.');
    await expect(brief).toHaveText(['Engineer building a booking app for clinics', 'Randburg, South Africa', 'Grants & backers, Programmes, Free tools, New customers, Jobs & side work, Money to claim']);
    await expect(page.getByLabel('Trading name')).toHaveValue('Clinic Queue');
    await pick('Retired');
    expect(await areas()).toEqual(['backing', 'claims', 'community', 'health', 'home', 'programmes', 'tools']);
    await expect(project).toHaveValue('Clinic Queue');
    await expect(page.getByRole('group', { name: 'Is it a registered company?' })).toBeVisible();
    // Once they choose for themselves, a stage changes nothing.
    await page.getByRole('checkbox', { name: 'Free tools' }).uncheck();
    await pick('Looking for work');
    expect(await areas()).toEqual(['backing', 'claims', 'community', 'health', 'home', 'programmes']);
    // Nothing that is searched with is out of sight, and an empty line isn't shown.
    await page.getByLabel('Who are you, in a line?').fill('');
    await page.getByLabel('Where are you based?').fill('Soweto, South Africa');
    await expect(brief).toHaveText(['Soweto, South Africa', 'Grants & backers, Programmes, Money to claim, Home & energy, Health & care, Community']);

    const sent = page.waitForRequest((r) => r.method() === 'PUT' && r.url().endsWith('/api/profile'));
    await page.getByRole('button', { name: 'Looks right, start looking' }).click();
    const { profile, first_name } = (await sent).postDataJSON();
    // Only what was changed on this form is sent, and the rest is still there.
    expect(first_name).toBeUndefined();
    expect(profile).toEqual({ stage: 'jobseeking', headline: '', location: 'Soweto, South Africa', seeking: ['backing', 'programmes', 'claims', 'home', 'health', 'community'] });
    await expect(h1(page)).toHaveText('Looking for what’s open to you, Kagiso.');
    expect((await me(page)).profile).toMatchObject({ ...profile, organization: 'Clinic Queue', website: 'https://clinicqueue.example', industry: 'Clinic software', registered: false });

    // Someone without a project isn't asked about one, until they say they are building something.
    await as(page, 'retired', 'review');
    await page.goto('/');
    await expect(page.locator('[data-field=stage] .snap-k')).toHaveText(['Work, study and home', 'Building something']);
    await expect(project).toBeHidden();
    await pick('Building a startup');
    await project.fill('Maths Verandah');
    await pick('Retired');
    await expect(project).toHaveValue('Maths Verandah');
    // Without a project, "registered" is about nothing, so it isn't asked and isn't sent. (The press right after a stage
    // counts: what is written under the stages may not change and move this one away.)
    await page.getByRole('radio', { name: 'Yes', exact: true }).check();
    await project.fill('');
    await pick('In a job');
    await expect(project).toBeHidden();
    await expect(page.getByRole('group', { name: 'Is it a registered company?' })).toBeHidden();
    await pick('Retired');
    // A place and a site that aren't, each next to its field and with the page's own apostrophes.
    const go = page.getByRole('button', { name: 'Looks right, start looking' });
    for (const [label, text, message] of [['Where are you based?', 'www.maths.example', 'We need a town or city here, like Soweto, South Africa.'], ['Where are you based?', '3201', 'We need a town or city here, like Soweto, South Africa.']]) {
      await page.getByLabel(label).fill(text);
      await go.click();
      await expect(page.locator('.field-error')).toHaveText([message]);
      await expect(page.getByLabel(label)).toBeFocused();
    }
    // Emptied of everything there is to search with, the form says what it needs.
    await page.getByLabel('Where are you based?').fill('Pietermaritzburg, South Africa');
    await page.getByLabel('Who are you, in a line?').fill('');
    await page.getByLabel('What you’re working on, or what would help').fill('');
    for (const id of await areas()) await page.locator(`[name=seeking][value=${id}]`).uncheck();
    await expect(brief).toHaveText(['Pietermaritzburg, South Africa', 'Everything that could help']);
    // What we search with is never out of sight: the closed part says what is in it, also after a change.
    const more = page.locator('details summary .hint');
    await expect(more).toHaveText(/^Gardening, choir, maths teaching/);
    await page.getByText('More details').click();
    for (const name of ['Remove gardening', 'Remove choir', 'Remove maths teaching']) await page.getByRole('button', { name }).click();
    await page.getByLabel('Languages you’re comfortable in').fill('isiZulu');
    await page.getByText('More details').click();
    await expect(more).toHaveText(/^(English, )?isiZulu$/i);
    await page.getByText('More details').click();
    await page.getByRole('button', { name: 'Looks right, start looking' }).click();
    await expect(page.locator('.field-error')).toHaveText(/^We need a little more to go on\. Fill in "Who are you, in a line\?" or tick something under "What would help\?"\.$/);
    await expect(page.getByLabel('Who are you, in a line?')).toBeFocused();
    await page.getByLabel('Who are you, in a line?').fill('Retired maths teacher\nwho still tutors');
    await go.click();
    await expect(h1(page)).toHaveText('Looking for what’s open to you, Saroj.');
    expect((await me(page)).profile).toMatchObject({ headline: 'Retired maths teacher who still tutors', goals: '', stage: 'retired', organization: '', interests: [], skills: [] });
    expect((await me(page)).profile).not.toHaveProperty('registered');

    // A draft that found no stage begins with a broad mix, and the first stage they pick takes that back. What it took from
    // their own words stays.
    for (const [drafted, then] of [[['work', 'study', 'claims', 'community'], []], [['study', 'claims'], ['claims', 'study']]]) {
      await page.unrouteAll({ behavior: 'wait' });
      await alter(page, '/api/me', (r) => { if (r.user.onboarding === 'review') Object.assign(r.profile, { stage: '', seeking: drafted }); });
      await as(page, 'founder', 'review');
      await page.goto('/');
      await expect.poll(areas).toEqual([...drafted].sort());
      await pick('Raising money for a startup');
      expect(await areas()).toEqual(['backing', 'customers', 'programmes', ...then].sort());
    }
    // An address that isn't one, at its field.
    await page.getByLabel('Its website').fill('clinic queue');
    await go.click();
    await expect(page.locator('.field-error')).toHaveText(['That doesn’t look like a web address. Try something like example.com.']);
    await expect(page.getByLabel('Its website')).toBeFocused();
  });
});

// What a person's page gets from the server, changed on its way in: for texts and mixes the samples don't have.
const alter = (page, path, change) => page.route((url) => url.pathname === path, async (route) => {
  const response = await route.fetch();
  if (!response.ok()) return route.fulfill({ response }); // not signed in yet
  const json = await response.json();
  change(json);
  await route.fulfill({ response, json });
});
const card = (page, title) => page.getByRole('article', { name: title });
const toast = (page) => page.locator('#toasts .toast').last();
const inDays = (days, year) => { const d = new Date(); d.setDate(d.getDate() + days); return d.toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: year || d.getFullYear() !== new Date().getFullYear() ? 'numeric' : undefined }); };

test.describe('the page', () => {
  test.beforeEach(async ({ request }) => { test.skip(!(await isMock(request)), 'needs the mock'); });

  test('a find says who runs it, what we checked and when it closes', async ({ page }) => {
    await as(page, 'founder', 'dashboard', { facts: ['youth', 'township_or_rural', 'equity', 'woman'] });
    await page.goto('/');
    const grants = card(page, 'Prototype grants for health software, round 3');
    await says(grants, 'Highveld Innovation Fund', 'highveldfund.example', 'Grant, up to R250 000', 'Next step', 'Send the two-page plan by the closing date.');
    await expect(grants.locator('.signal')).toHaveText(['Official site', 'Page checked', 'Strong fit']);
    await expect(grants.getByRole('link', { name: 'Open the page: Prototype grants for health software, round 3' })).toHaveAttribute('href', 'https://highveldfund.example/prototype-grants-for-health-software-round-3');
    await expect(grants.locator('.card-do')).toHaveText(/^Open the page/);
    // A page we haven't read, on a site we don't know: a warning, and no praise however well it fits.
    const credits = card(page, 'Cloud credits for first-time builders');
    await expect(credits.locator('.signal')).toHaveText(['We haven’t read this page. Check who runs it before you give any details.']);
    await expect(credits.locator('.card-foot > :first-child')).toHaveClass(/signal-unread/);
    await expect(page.locator('.list')).not.toContainText('Verified');
    // Up to 45 days ahead the date and the days; after that the date; and often there is none.
    const when = (title) => card(page, title).locator('.fact').first();
    await expect(when('Prototype grants for health software')).toHaveText(`Closes ${inDays(38).replace(/ \d{4}$/, '')}, in 38 days`);
    await expect(when('Short course: the rules for health apps')).toHaveText(`Closes ${inDays(45).replace(/ \d{4}$/, '')}, in 45 days`);
    await expect(when('Everyday health app prize')).toHaveText(`Closes ${inDays(52)}`);
    await expect(when('Open data on clinic waiting times')).toHaveText('No deadline listed');
    // What only a group's search found has no reason, so its card has no line for one.
    await expect(grants.locator('.card-why')).toHaveCount(1);
    await expect(card(page, 'Youth enterprise grant')).toBeVisible();
    await expect(card(page, 'Youth enterprise grant').locator('.card-why')).toHaveCount(0);

    const chips = page.getByRole('group', { name: 'Filter by kind' }).getByRole('button');
    await expect(chips).toHaveText(['All15', 'Grants6', 'Programmes3', 'Free tools2', 'Customers1', 'Jobs1', 'Study1', 'Worth a look1']);
    await page.getByRole('button', { name: 'Grants & backers, 6' }).click();
    await expect(page.locator('.card')).toHaveCount(6);

    // An official site we couldn't read is still official, but whether this is open is for them to check.
    await as(page, 'retired', 'dashboard');
    await page.goto('/');
    const unsure = card(page, 'Geyser blankets and ceiling insulation');
    await expect(unsure.locator('.signal')).toHaveText(['Official site', 'We couldn’t confirm it’s still open, so check first.']);

    // Every find of both keeps the rules for one: an amount says what kind of money it is, a limit is the programme's
    // own rule, and the reason is about what they do, never about a group. The site's icon stays on our server.
    for (const persona of ['founder', 'retired']) {
      await as(page, persona, 'dashboard', { facts: ['youth', 'senior', 'woman', 'equity', 'disability', 'township_or_rural', 'income'] });
      const { items } = await (await page.request.get('/api/opportunities')).json();
      const { finds } = await (await page.request.get('/api/account/export')).json();
      expect(items).toHaveLength(15);
      for (const it of items) {
        if (/\d{3}/.test(it.value)) expect(it.value).toMatch(/grant|loan|bursary|rebate|prize|credits|pilot|course|for a share|an hour|a script/i);
        expect(it.why).not.toMatch(/young|youth|under 35|over 60|senior|pensioner|wom[ae]n|black|disab|township|rural|income/i);
        expect(it.summary && it.action, it.title).toBeTruthy();
        expect(it).toMatchObject({ site_icon: '' });
        expect(it).not.toHaveProperty('only_for');
      }
      const limited = finds.filter((f) => f.only_for.length);
      expect(limited).toHaveLength(3);
      for (const f of limited) expect(f.summary).toMatch(/\. For [^.]+\.$/);
      expect(finds[0].site_icon).toMatch(/^https:/);
    }
  });

  test('the agent button offers to prepare, never to apply for someone', async ({ page }) => {
    // The next step decides first, in this order; an application, a form or a claim goes by what it is for.
    const rows = [
      ['Email your CV to apply.', 'home', 'Tailor my CV'], ['Send your résumé.', 'study', 'Tailor my CV'], ['Write a cover letter.', 'other', 'Tailor my CV'],
      ['Send a bid and book a call.', 'tools', 'Prepare my bid'], ['Answer the RFQ.', 'customers', 'Prepare my bid'],
      ['Nominate yourself and book.', 'work', 'Draft my entry'], ['Send your entry.', 'backing', 'Draft my entry'],
      ['Book a slot, then apply.', 'claims', 'Help me book'], ['Sign up on the site.', 'backing', 'Help me sign up'],
      ['Register by email.', 'health', 'Help me register'], ['RSVP to the office.', 'study', 'Help me register'],
      ['Send the two-page plan by the closing date.', 'backing', 'Draft my application'], ['Phone the office.', 'work', 'Draft my message'], ['Write to them.', 'home', 'Draft my message'],
      ...[['backing', 'Draft my application', 'Draft my application'], ['programmes', 'Draft my application', 'Draft my application'], ['customers', 'Draft my application', 'Draft my message'], ['tools', 'Fill in my form', 'List what I’ll need'],
        ['work', 'Tailor my CV', 'Tailor my CV'], ['study', 'List what I’ll need', 'List what I’ll need'], ['claims', 'List what I’ll need', 'List what I’ll need'], ['home', 'List what I’ll need', 'List what I’ll need'],
        ['health', 'Fill in my form', 'List what I’ll need'], ['community', 'Fill in my form', 'List what I’ll need'], ['other', 'Fill in my form', 'List what I’ll need'],
      ].flatMap(([area, form, nothing]) => [['Apply online.', area, form], ['Claim the refund.', area, form], ['Have a look.', area, nothing]]),
    ];
    await alter(page, '/api/opportunities', (r) => { r.items = rows.map(([action, category, title], i) => ({ ...r.items[0], id: 9000 + i, title: `${title} ${i}`, action, category })); });
    await as(page, 'founder', 'dashboard');
    await page.goto('/');
    await expect(page.locator('.card')).toHaveCount(rows.length);
    const labels = await page.locator('.card').evaluateAll((cards) => cards.map((c) => [c.querySelector('.card-next span:last-child').textContent, c.querySelector('.card-cat').textContent, c.querySelector('.agent-label').textContent]));
    expect(labels.map(([step, , label]) => `${step} ${label}`)).toEqual(rows.map(([step, , label]) => `${step} ${label}`));
    expect(labels.map((l) => l[2]).join()).not.toMatch(/for me\b|\bme up\b/i);
    const writes = [];
    page.on('request', (r) => { if (r.method() !== 'GET') writes.push(r.url()); });
    const agent = page.locator('.card [data-action="agent"]').first();
    await expect(agent).toHaveAttribute('data-tip', 'We’d prepare this for you to check and send');
    await agent.click();
    await expect(agent).toHaveText('Restricted in demo');
    expect(writes).toEqual([]);
  });

  test('looking again: something new, nothing new, a search that fails, and a note that steers', async ({ page }) => {
    await as(page, 'founder', 'dashboard');
    await page.goto('/');
    const again = page.getByRole('button', { name: 'Look again' });
    await again.click();
    await expect(page.locator('#announcer')).toHaveText('Looking for new finds.');
    await says(page.locator('.refresh-bar'), 'Looking');
    await expect(toast(page)).toHaveText('3 new finds added to the top.', { timeout: 30_000 });
    await expect(page.locator('.hero-summary')).toHaveText(/^15 finds for you · 3 new · updated just now · we look again in \d+ days$/);
    await expect(page.locator('.card-title')).toHaveText([/^Bookkeeping basics for first founders/, /^Testers wanted: scheduling tools for nurses/, /^Founders’ breakfast, Johannesburg/, ...Array(12).fill(/./)]);
    await expect(page.locator('.badge', { hasText: 'New' })).toHaveCount(3);
    await again.click();
    await expect(toast(page)).toHaveText('You’re up to date. Nothing new since last time.', { timeout: 30_000 });
    await page.request.post('/__mock/next', { data: { discover: 'fail' } });
    await again.click();
    await expect(toast(page)).toContainText('Everything on your page is safe.', { timeout: 30_000 });
    await expect(page.locator('.card')).toHaveCount(15);
    await toast(page).getByRole('button', { name: 'Try again' }).press('Enter');
    await expect(page.locator('.refresh-bar')).toBeVisible();
    await expect(h1(page)).toBeFocused();
    await expect(page.locator('.refresh-bar')).toHaveCount(0, { timeout: 30_000 });
    await page.getByRole('button', { name: 'Steer' }).click();
    await page.getByLabel('What should we look for, or skip?').fill('More grants, fewer competitions');
    await page.getByLabel('Look again now').check();
    await page.getByRole('button', { name: 'Add note' }).click();
    await expect(toast(page)).toHaveText('Got it. Looking with your note now.');
    await expect(page.locator('.notes')).toContainText('More grants, fewer competitions');
  });

  test('one find, a guide with one name in it, and none', async ({ page }) => {
    const sheet = page.locator('.sheet');
    await as(page, 'founder', 'dashboard', { cap: 1, guide: 'one' });
    await page.goto('/');
    await expect(page.locator('.hero-summary')).toHaveText(/^1 find for you ·/);
    await says(sheet, 'This is the one open right now that fits you well. We’d rather show you that than pad the page. Widen what we look for');
    await page.getByRole('button', { name: 'Widen what we look for' }).click();
    await expect(page.getByRole('dialog', { name: 'Your profile' })).toBeVisible();
    await expect(page.getByRole('switch', { name: ONLY_FOR })).not.toBeChecked();
    await page.keyboard.press('Escape');
    await page.getByRole('tab', { name: 'Who can help' }).click();
    await says(sheet, 'Highveld Innovation Fund', 'Checked 2 hours ago.');
    await expect(page.getByText(/Where to start|marked Now/)).toHaveCount(0);
    await as(page, 'founder', 'dashboard', { guide: 'two' });
    await page.goto('/?tab=people');
    await expect(page.locator('.icard')).toHaveCount(2);
    await expect(page.getByText(/Where to start|marked Now/)).toHaveCount(0);
    // A guide that is built after a first search failed doesn't hide that it did.
    await as(page, 'founder', 'failed');
    await page.request.post('/api/guide/refresh', { data: {} });
    await expect.poll(async () => (await me(page)).last_run.kind).toBe('guide');
    await page.goto('/');
    await says(page.locator('.state'), 'This search didn’t finish', 'Something went wrong on our side. Your profile is saved, so trying again is quick.', 'Start with “Who can help”.');
    // Without a name in the guide, the way in is what can be claimed. Without either, nothing is promised.
    await alter(page, '/api/me', (r) => { if (r.guide) r.guide.people = []; });
    await as(page, 'founder', 'failed');
    await page.goto('/');
    await says(page.locator('.state'), 'Your guide is ready, though. Start with “Worth claiming”.');
    await as(page, 'founder', 'empty');
    await page.goto('/');
    await says(page.locator('.state'), 'Your “Worth claiming” tab doesn’t depend on deadlines, so start there.');
    for (const [state, line] of [['failed', 'Everything on your page is safe.'], ['empty', 'Widening what you’re looking for usually helps.']]) {
      await as(page, 'founder', state, { guide: 'empty' });
      await page.goto('/');
      await says(page.locator('.state'), line);
      await expect(page.locator('.state')).not.toContainText(/guide is ready|start there/);
    }
  });

  test('the switch: off, on with nothing ticked, on, and off again', async ({ page }) => {
    const urls = [];
    page.on('request', (r) => urls.push(r.url()));
    page.on('framenavigated', (f) => urls.push(f.url()));
    await page.addInitScript(() => { // everything a screen reader would be told
      window.said = [];
      addEventListener('DOMContentLoaded', () => { for (const id of ['announcer', 'toasts']) new MutationObserver(() => window.said.push(document.getElementById(id).textContent)).observe(document.getElementById(id), { childList: true, subtree: true }); });
    });
    await as(page, 'founder', 'dashboard');
    await page.goto('/');
    const editor = page.getByRole('dialog', { name: 'Your profile' }), sw = page.getByRole('switch', { name: ONLY_FOR });
    const groups = editor.getByRole('group', { name: 'Which apply to you, or to someone you’re asking for?' });
    const save = () => editor.getByRole('button', { name: 'Save changes' }).click();
    const facts = async () => (await me(page)).profile.facts;
    expect(await facts()).toBeUndefined();

    await page.getByRole('button', { name: 'Choose which apply to you' }).click();
    await expect(sw).toBeFocused();
    await expect(sw).toBeChecked();
    await expect(sw).toHaveAccessibleDescription(/^Some funding, bursaries and support are only open to certain people/);
    await expect(groups.getByRole('checkbox')).toHaveCount(7);
    await expect(groups.getByRole('checkbox', { checked: true })).toHaveCount(0);
    await says(editor, 'Your ticks stay on our server and are compared there with what each page says.', 'Switch this off and save, and they’re deleted.', 'Tick only what you’re happy to share.', 'Youth grants, learnerships and first-job programmes mostly stop at 34 or 35', 'If none of these apply, save with nothing ticked and we won’t mention it again.');
    await expect(groups.getByRole('checkbox', { name: 'Under 35' })).toHaveAccessibleDescription('Youth grants, learnerships and first-job programmes mostly stop at 34 or 35');
    await save();
    await expect(toast(page)).toHaveText('Saved.');
    expect(await facts()).toEqual([]);
    await expect(page.getByText('We left out')).toHaveCount(0);
    await expect(page.locator('.card')).toHaveCount(12);

    const edit = async () => { await page.getByRole('button', { name: 'Settings and account' }).click(); await page.getByRole('button', { name: 'Edit your profile' }).click(); };
    // Off again with nothing ticked: there was nothing to delete, so nothing says so.
    await edit();
    await sw.uncheck();
    await save();
    await expect(toast(page)).toHaveText('Saved.');
    expect(await facts()).toBeUndefined();
    await edit();
    await expect(sw).not.toBeChecked();
    await sw.check();
    await groups.getByRole('checkbox', { name: 'Under 35' }).check();
    await groups.getByRole('checkbox', { name: 'Living in a township or rural area' }).check();
    await save();
    await expect(toast(page)).toHaveText('Saved. We’re looking again with your changes.');
    const youth = card(page, 'Youth enterprise grant'), area = card(page, 'Township founders’ launch fund');
    await expect(youth).toBeVisible({ timeout: 30_000 });
    await expect(area).toBeVisible();
    // What the search did for those ticks is told without naming them.
    const { searches } = await (await page.request.get('/api/account/export')).json();
    const [latest, ...rest] = searches.filter((s) => s.kind === 'discover' && s.steps.length);
    expect(latest.steps).toContain('Searching: more programmes near you');
    expect(rest).toEqual([]);
    expect(JSON.stringify(searches)).not.toMatch(/youth|under 35|township|rural/i);
    await youth.getByRole('button', { name: /^Save:/ }).click();

    await edit();
    await expect(groups.getByRole('checkbox', { checked: true })).toHaveCount(2);
    await sw.uncheck();
    await expect(groups).toBeHidden();
    await save();
    await expect(toast(page)).toHaveText('Saved. Your ticks are deleted, and so is what they brought in. Anything you saved stays.');
    await expect(area).toHaveCount(0);
    await expect(youth).toBeVisible();
    expect(await facts()).toBeUndefined();
    await says(page.locator('.sheet'), 'We left out one thing that’s only open to a certain group.');
    // None of it was ever said aloud or put in an address.
    const said = await page.evaluate(() => window.said.join('\n'));
    expect(said).toContain('3 new finds added to the top.'.slice(2));
    expect(said + urls.join('\n')).not.toMatch(/under 35|township|rural|youth|facts=/i);
  });

  test('a saved find joins the key dates, and takes the place of the guide’s own copy', async ({ page }) => {
    await as(page, 'retired', 'dashboard');
    await page.goto('/');
    const dates = page.getByRole('tab', { name: 'Key dates' }), titles = page.locator('.timeline .icard-title');
    const save = (title) => card(page, title).getByRole('button', { name: /^Saved?:/ }).click();
    await save('Eye tests at Clinic Week');
    await expect(dates).toHaveText('Key dates4');
    await save('Property rates rebate, 2027 round');
    await expect(dates).toHaveText('Key dates4');
    await dates.click();
    await expect(titles).toHaveText(['Eye tests at Clinic Week', 'Clinic Week', 'Property rates rebate, 2027 round', 'Government bursary, next year’s round']);
    const mine = page.locator('.tl-item', { hasText: 'Property rates rebate' });
    await expect(mine.locator('.pill')).toHaveText(['Closes', 'Saved']);
    await says(mine, inDays(60, true).replace(/ (\w{3})\w* /, ' $1 '), 'in 60 days', 'Take the form and a rates bill to the municipal office.', 'valleylocal.example');
    // Taken back, the guide's own date returns.
    await page.getByRole('tab', { name: 'Finds' }).click();
    await save('Property rates rebate, 2027 round');
    await dates.click();
    await expect(titles).toHaveText(['Eye tests at Clinic Week', 'Clinic Week', 'Rates rebate closes', 'Government bursary, next year’s round']);
    // Not for her: then its date isn't either.
    await page.getByRole('tab', { name: 'Finds' }).click();
    await card(page, 'Property rates rebate, 2027 round').getByRole('button', { name: 'Not for me' }).click();
    await expect(page.getByRole('tab', { name: 'Finds' })).toHaveText('Finds11');
    await page.goto('/?tab=dates');
    await expect(titles).toHaveText(['Eye tests at Clinic Week', 'Clinic Week', 'Government bursary, next year’s round']);
    // Once it has closed it stays with what she saved, but there is nothing left to prepare, and no date to wait for.
    const yesterday = new Date(Date.now() - 86400000);
    const ymd = [yesterday.getFullYear(), yesterday.getMonth() + 1, yesterday.getDate()].map((x) => String(x).padStart(2, '0')).join('-');
    await alter(page, '/api/opportunities', (r) => { for (const i of r.items) if (i.title === 'Eye tests at Clinic Week') Object.assign(i, { deadline: ymd, score: 95 }); });
    await page.goto('/saved');
    const tests = card(page, 'Eye tests at Clinic Week');
    await expect(tests.locator('.fact').first()).toHaveText(`Closed ${inDays(-1).replace(/ \d{4}$/, '')}`);
    await expect(tests.getByRole('link', { name: /^Open the page/ })).toBeVisible();
    await expect(tests.locator('[data-action="agent"]')).toHaveCount(0);
    await expect(tests.getByText('Top pick')).toHaveCount(0);
    await dates.click();
    await expect(titles).toHaveText(['Clinic Week', 'Government bursary, next year’s round']);
    await page.unrouteAll({ behavior: 'wait' });
    // Without a guide, what she saved is still there.
    await as(page, 'retired', 'guide_failed');
    await page.goto('/');
    await save('Eye tests at Clinic Week');
    await dates.click();
    await expect(titles).toHaveText(['Eye tests at Clinic Week']);
    await page.getByRole('tab', { name: 'Who can help' }).click();
    await says(page.locator('.sheet'), 'We couldn’t build your guide this time');
  });

  test('the guide: each card ends with its site, refreshing it, a refresh that fails, and one never built', async ({ page }) => {
    const refresh = page.getByRole('button', { name: 'Refresh guide' }), sheet = page.locator('.sheet'), head = page.locator('.intel-head');
    await as(page, 'founder', 'dashboard');
    await page.goto('/?tab=people');
    await expect(page.locator('.icard-title')).toHaveText(['Highveld Innovation Fund', 'Stoep Mentors', 'Randburg Makers’ Hall', 'Marula Founders', 'Sandveld Clinics', 'Dassie Capital']);
    await expect(page.locator('.icard .pill')).toHaveText(['Now', 'Now', 'Now', 'Next', 'Next', 'Later']);
    const chart = page.getByRole('img', { name: 'Who to approach, from soonest at the centre to later at the edge' });
    await expect(chart.locator('.dot-label')).toHaveText(['Highveld Fund', 'Stoep Mentors', 'Makers’ Hall', 'Marula Founders', 'Sandveld Clinics', 'Dassie Capital']);
    await expect(chart.locator('.ring-label')).toHaveText(['Now', 'Next', 'Later']);
    for (const [tab, sites] of [['people', ['highveldfund.example', 'stoepmentors.example', 'makershall.example', 'marulafounders.example', 'sandveldclinics.example', 'dassiecapital.example']],
      ['claims', ['ipclinic.example', 'firstcompany.example', 'revenue.example', 'ledgerroom.example']], ['dates', ['revenue.example', 'highveldfund.example', 'healthrules.example', 'marulafounders.example']]]) {
      await page.goto(`/?tab=${tab}`);
      // One link on each card, and it is a button. Its address is beside it, with the page's date, but not next to a key date.
      await expect(page.locator('.icard-go p')).toHaveText(sites.map((s) => new RegExp(`^${s.replace('.', '\\.')}${tab === 'dates' ? '' : ' · Page from \\d+ \\w+ \\d{4}'}$`)));
      await expect(page.locator('.icard a')).toHaveCount(sites.length);
      const links = page.locator('.icard').getByRole('link', { name: /^Open the page: ./ });
      expect(await links.evaluateAll((all) => all.map((a) => new URL(a.href).hostname))).toEqual(sites);
      await expect(page.locator('.icard p:empty')).toHaveCount(0);
    }
    await expect(page.locator('.tl-item .pill')).toHaveText(['Due', 'Opens', 'Rule change', 'Opens']);

    await page.goto('/?tab=claims');
    await says(head, 'Checked 2 hours ago.');
    await refresh.click();
    await expect(toast(page)).toHaveText('Checking your guide again. It updates here when it’s done.');
    await expect(page.getByRole('button', { name: 'Refreshing…' })).toBeDisabled();
    await says(page.locator('.refresh-bar'), 'Your guide');
    await expect(toast(page)).toHaveText('Your guide is up to date.', { timeout: 30_000 });
    await says(head, 'Checked just now.');
    await page.request.post('/__mock/next', { data: { guide: 'fail' } });
    await refresh.click();
    await expect(toast(page)).toHaveText('We couldn’t refresh your guide this time. What you had is still here.', { timeout: 30_000 });
    await expect(page.locator('.icard')).toHaveCount(4);

    // Never built: no toasts, only the card that changes, whichever search builds it.
    await as(page, 'retired', 'guide_failed');
    await page.request.post('/__mock/next', { data: { guide: 'fail' } });
    await page.goto('/?tab=people');
    const again = page.getByRole('button', { name: 'Try again' });
    await again.click();
    await says(sheet, 'Building your guide');
    await says(sheet, 'We couldn’t build your guide this time');
    await expect(page.locator('#toasts')).toBeEmpty();
    await again.click();
    await expect(page.locator('.icard-title')).toHaveText(['Valley Advice Office', 'Midlands Bursary Trust', 'Valley Municipality, rates desk', 'Carers’ Circle'], { timeout: 30_000 });
    await as(page, 'retired', 'guide_failed');
    await page.goto('/?tab=claims');
    await page.getByRole('button', { name: 'Look again' }).click();
    await says(sheet, 'Building your guide');
    await expect(page.locator('.icard-title')).toHaveText(['Medicine delivery', 'Library books brought to your door'], { timeout: 30_000 });
  });

  test('HTML in a guide or a find is only ever text, and a link that isn’t one leads nowhere', async ({ page }) => {
    const bad = '<img src=x onerror=alert(1)><b>free</b>', src = { url: 'javascript:alert(1)', title: bad, date: null };
    page.on('dialog', (d) => { throw new Error(`the page ran something: ${d.message()}`); });
    await alter(page, '/api/me', (r) => {
      r.user.first_name = bad;
      r.guide.people = [{ name: bad, short: bad, kind: bad, when: 'now', summary: bad, start: bad, source: src }, ...r.guide.people];
      r.guide.claims = [{ title: bad, value: bad, who: bad, summary: bad, how: bad, source: src }];
      r.guide.dates = [{ title: bad, kind: 'rule', date: '2027-03-01', last: null, place: bad, summary: bad, source: src }];
    });
    await alter(page, '/api/opportunities', (r) => { r.items = r.items.map((i) => ({ ...i, title: bad, organization: bad, summary: bad, why: bad, action: bad, value: bad, location: bad, url: 'javascript:alert(1)' })); });
    await as(page, 'founder', 'dashboard');
    for (const [path, ready, n] of [['/', '.card', 7], ['/?tab=people', '.icard', 4], ['/?tab=claims', '.icard', 5], ['/?tab=dates', '.icard', 3]]) {
      await page.goto(path);
      const first = page.locator(ready).first();
      await expect(first).toContainText(bad);
      expect((await first.innerText()).split(bad).length - 1, path).toBeGreaterThanOrEqual(n);
      await expect(page.locator('#app :is(img, b:text-is("free"), [href^="javascript"])')).toHaveCount(0);
      await expect(first.getByRole('link')).toHaveCount(0);
    }
  });

  test('changing the profile and the settings, and leaving for good', async ({ page }) => {
    const mail = email('leaver');
    await as(page, 'founder', 'dashboard', { email: mail, password: 'correct horse' });
    await page.goto('/settings');
    const drawer = page.getByRole('dialog', { name: 'Settings' }), editor = page.getByRole('dialog', { name: 'Your profile' });
    const save = () => editor.getByRole('button', { name: 'Save changes' }).click();
    await drawer.getByRole('button', { name: 'Edit your profile' }).click();
    // A name, a link or a project starts no search, and the name shows at once wherever they see it.
    await expect(editor.getByText('More details')).toBeVisible();
    await editor.getByLabel('First name').fill('Thandeka Zinhle');
    await editor.getByLabel('Startup or project name').fill('Clinic Line');
    await save();
    await expect(toast(page)).toHaveText('Saved.');
    await expect(h1(page)).toHaveText('Your finds, Thandeka Zinhle');
    await expect(page.getByRole('button', { name: 'Settings and account' })).toHaveText('TZ');
    await page.getByRole('button', { name: 'Settings and account' }).click();
    await drawer.getByRole('button', { name: 'Edit your profile' }).click();
    await editor.getByLabel('Where are you based?').fill('');
    await save();
    await expect(editor.locator('.field-error')).toHaveText(/^Add your town or city and country/);
    await editor.getByLabel('First name').fill('ዮሐንስ');
    // The groups are worded for where they live, by the rule the searches use, and a town that could be anywhere is asked about.
    const near = editor.getByLabel('Where are you based?'), equity = editor.locator('[data-field=facts] b').nth(3);
    const asks = editor.locator('.field', { has: page.getByLabel('Where are you based?') }).locator('.hint');
    for (const [town, here] of [['Rustenburg, North West', true], ['Kimberley, Canada', false], ['Khayelitsha', true], ['Bethlehem', false], ['Bethlehem, Free State', true]]) {
      await near.fill(town);
      await near.blur();
      await expect(equity).toHaveText(here ? 'African, Coloured or Indian (B‑BBEE)' : 'From an under-represented group');
      await expect(asks).toHaveText(town === 'Bethlehem' ? 'Which country is that in? Add it after a comma.' : 'Your town or city, and the country.');
    }
    await near.fill('Lyon, France');
    await expect(equity).toHaveText('From an under-represented group');
    await save();
    await expect(toast(page)).toHaveText('Saved. We’re looking again with your changes.');
    await expect(h1(page)).toHaveText('Your finds, ዮሐንስ');
    await expect(page.getByRole('button', { name: 'Settings and account' })).toHaveText('ዮ');

    await page.getByRole('button', { name: 'Settings and account' }).click();
    await drawer.getByLabel('Only when I ask').check();
    await says(drawer, 'We’ll only look when you press Look again.');
    await drawer.getByRole('switch').click();
    await expect(drawer.locator('.restricted')).toHaveText('Restricted in demo');
    await expect(drawer.getByRole('switch')).not.toBeChecked();
    await drawer.getByRole('button', { name: 'Delete my account' }).click();
    await drawer.getByLabel('Your password', { exact: true }).fill('correct horse');
    await page.keyboard.press('Enter');
    await expect(page.locator('.notice')).toHaveText('Your account and everything in it has been deleted.');
    expect((await page.request.post('/api/auth/login', { data: { email: mail, password: 'correct horse' } })).status()).toBe(401);
  });
});

// Searches that start, end or can't start while the page looks the other way.
test.describe('while the page is open', () => {
  anyone.beforeEach(async ({ request }) => { anyone.skip(!(await isMock(request)), 'needs the mock'); });

  anyone('a run that ends between two answers is noticed, and so is a search that follows straight after another', async ({ page }) => {
    // While its colours are being chosen the page also asks for the account. By then the run has ended: only the next
    // question about the run can tell.
    let asked = 0;
    await alter(page, '/api/me', (r) => { if (++asked > 1) r.run = null; });
    for (const [extra, go, title] of [[{ kind: 'individual', persona: 'founder', photo: 'late' }, 'Looks right, start looking', 'Your finds, Kagiso'], [{}, 'Looks right, start prospecting', 'Salt & Ember Catering']]) {
      await seed(page, 'review', extra);
      asked = 0;
      await page.goto('/');
      await page.getByRole('button', { name: go }).click();
      await expect(page.locator('.card').first()).toBeVisible({ timeout: 30_000 });
      await expect(h1(page)).toHaveText(title);
      expect(asked).toBeGreaterThan(1);
    }
    await page.unrouteAll({ behavior: 'wait' });

    // A note given during a search gets one of its own the moment that ends. Each tells what it found.
    await as(page, 'founder', 'dashboard');
    await page.goto('/');
    await page.getByRole('button', { name: 'Steer' }).click();
    await page.getByLabel('What should we look for, or skip?').fill('More grants');
    await page.getByLabel('Look again now').check();
    await page.getByRole('button', { name: 'Look again', exact: true }).click();
    await expect.poll(async () => (await me(page)).run.status, { intervals: [50] }).toBe('running');
    const { id } = (await me(page)).run;
    await page.getByRole('button', { name: 'Add note' }).click();
    await expect(page.locator('#toasts')).toContainText('3 new finds added to the top.', { timeout: 30_000 });
    await expect(page.locator('.card')).toHaveCount(15);
    await expect(toast(page)).toHaveText('You’re up to date. Nothing new since last time.', { timeout: 30_000 });
    await expect(page.locator('.refresh-bar')).toHaveCount(0);
    expect((await me(page)).last_run.id).toBeGreaterThan(id);
  });

  test('a search that starts on its own shows up, and a time that has passed is never given', async ({ page }) => {
    await page.clock.install();
    await as(page, 'founder', 'dashboard', { next: 3 });
    await page.goto('/');
    await expect(page.locator('.card')).toHaveCount(12);
    await expect.poll(async () => (await me(page)).run).not.toBeNull();
    await expect(page.locator('.refresh-bar')).toHaveCount(0);
    await page.clock.fastForward(60_000); // it asks once a minute when one is due
    await says(page.locator('.refresh-bar'), 'Looking');
    await expect(toast(page)).toHaveText('3 new finds added to the top.', { timeout: 30_000 });
    await expect(page.locator('.card')).toHaveCount(15);

    // Back after more than ten minutes, it looks as well. A glance at another tab isn't worth a question.
    const hide = (hidden) => page.evaluate((v) => { Object.defineProperty(document, 'hidden', { configurable: true, value: v }); document.dispatchEvent(new Event('visibilitychange')); }, hidden);
    await as(page, 'founder', 'dashboard');
    await page.goto('/');
    await expect(page.locator('.hero-summary')).toHaveText(/ · we look again in 5 days$/);
    const asked = [];
    page.on('request', (r) => { if (new URL(r.url()).pathname === '/api/me') asked.push(r.url()); });
    await hide(true);
    await page.request.post('/api/runs', { data: { kind: 'discover' } });
    await page.clock.fastForward(300_000);
    await hide(false);
    await expect(page.locator('.refresh-bar')).toHaveCount(0);
    expect(asked).toEqual([]);
    await hide(true);
    await page.clock.fastForward(660_000);
    await hide(false);
    await expect(page.locator('.refresh-bar')).toBeVisible();

    const past = Math.floor(Date.now() / 1000) - 60;
    await alter(page, '/api/opportunities', (r) => { r.next_refresh = past; });
    await alter(page, '/api/me', (r) => { r.settings.next_run_at = past; });
    await as(page, 'founder', 'dashboard');
    await page.goto('/settings');
    await says(page.getByRole('dialog', { name: 'Settings' }), 'We look again soon.');
    await expect(page.locator('.hero-summary')).toHaveText(/ · we look again soon$/);
  });

  test('when today’s searches are used up, nothing says that one has started', async ({ page }) => {
    await as(page, 'founder', 'dashboard', { own_searches: 0 });
    await page.goto('/');
    await page.getByRole('button', { name: 'Look again' }).click();
    await expect(toast(page)).toHaveText('You’ve looked again a few times today. You can look again tomorrow.');
    await page.getByRole('button', { name: 'Steer' }).click();
    await page.getByLabel('What should we look for, or skip?').fill('More grants');
    await page.getByLabel('Look again now').check();
    await page.getByRole('button', { name: 'Add note' }).click();
    await expect(toast(page)).toHaveText('Got it. We’ll use that the next time we look.');
    await page.goto('/settings');
    await page.getByRole('button', { name: 'Edit your profile' }).click();
    const editor = page.getByRole('dialog', { name: 'Your profile' });
    await editor.getByLabel('Where are you based?').fill('Durban, South Africa');
    await editor.getByRole('button', { name: 'Save changes' }).click();
    await expect(toast(page)).toHaveText('Saved. We’ve looked as often as we can today, so this counts from the next time.');
    await expect(page.locator('.refresh-bar')).toHaveCount(0);
    expect((await me(page)).profile.location).toBe('Durban, South Africa');
  });

  test('on a slow line a button shows that it is working, and asks once', async ({ page }) => {
    const sent = [];
    await page.route(/\/api\/(runs|guide\/refresh|theme\/refresh)$/, async (route) => {
      if (route.request().method() !== 'POST') return route.continue();
      sent.push(new URL(route.request().url()).pathname);
      await new Promise((r) => setTimeout(r, 700));
      await route.fulfill({ status: 429, json: { error: { code: 'rate_limited', message: 'Not today.' } } });
    });
    await as(page, 'founder', 'dashboard');
    for (const [path, name, asks] of [['/', 'Look again', '/api/runs'], ['/?tab=people', 'Refresh guide', '/api/guide/refresh'], ['/settings', 'Find a new background photo', '/api/theme/refresh']]) {
      await page.goto(path);
      const button = page.getByRole('button', { name });
      await button.click();
      await expect(button).toHaveAttribute('aria-busy', 'true');
      await button.dispatchEvent('click'); // a second press while it waits
      await expect(toast(page)).toHaveText('Not today.');
      await expect(button).not.toHaveAttribute('aria-busy', 'true');
      expect(sent.splice(0)).toEqual([asks]);
    }
  });
});

test.describe('nothing they typed or chose is lost', () => {
  anyone.beforeEach(async ({ request }) => { anyone.skip(!(await isMock(request)), 'needs the mock'); });

  anyone('an edited profile asks before it closes, however that was meant', async ({ page }) => {
    const ask = page.getByRole('dialog', { name: 'Leave without saving?' });
    for (const [extra, open, title, label] of [[{ kind: 'individual', persona: 'founder' }, 'Edit your profile', 'Your profile', 'First name'], [{}, 'Edit business profile', 'Business profile', 'Business name']]) {
      await seed(page, 'dashboard', extra);
      await page.goto('/');
      const first = page.getByRole('tab').nth(0), second = page.getByRole('tab').nth(1);
      await second.click();
      const address = page.url(), editor = page.getByRole('dialog', { name: title }), field = editor.getByLabel(label);
      const edit = async (press = 'click') => { await page.getByRole('button', { name: 'Settings and account' }).click(); await page.getByRole('button', { name: open })[press](); await expect(editor).toBeVisible(); };
      // The second half of a double click lands beside what the first half opened.
      await edit('dblclick');
      await page.waitForTimeout(300);
      await expect(editor).toBeVisible();
      // Unchanged, it just closes, and Back closes nothing but that.
      await page.keyboard.press('Escape');
      await expect(editor).toHaveCount(0);
      await edit();
      await page.goBack();
      await expect(editor).toHaveCount(0);
      expect(page.url()).toBe(address);
      await expect(second).toHaveAttribute('aria-selected', 'true');

      await edit();
      const was = await field.inputValue();
      await field.fill('Someone else');
      for (const leave of [() => page.keyboard.press('Escape'), () => page.mouse.click(4, 4), () => editor.getByRole('button', { name: 'Close' }).click(), () => page.goBack()]) {
        await leave();
        await expect(ask).toBeVisible();
        await expect(ask.getByRole('button', { name: 'Keep editing' })).toBeFocused();
        await page.keyboard.press('Enter');
        await expect(ask).toHaveCount(0);
        await expect(field).toHaveValue('Someone else');
      }
      // Leaving the site asks too, in the browser's own words.
      let asked = '';
      page.once('dialog', (d) => { asked = d.type(); return d.dismiss(); });
      await page.evaluate(() => { location.reload(); });
      await expect.poll(() => asked).toBe('beforeunload');
      await expect(field).toHaveValue('Someone else');
      // Selecting text that ends outside it isn't a click beside it.
      await field.scrollIntoViewIfNeeded();
      const at = await field.boundingBox();
      await page.mouse.move(at.x + 60, at.y + at.height / 2);
      await page.mouse.down();
      await page.mouse.move(4, 4, { steps: 5 });
      await page.mouse.up();
      await expect(editor).toBeVisible();
      await expect(ask).toHaveCount(0);
      await page.keyboard.press('Escape');
      await ask.getByRole('button', { name: 'Leave', exact: true }).click();
      await expect(editor).toHaveCount(0);
      expect(page.url()).toBe(address);
      // With nothing open, Back is Back.
      await page.goBack();
      await expect(first).toHaveAttribute('aria-selected', 'true');
      const { user } = await me(page);
      expect(user.first_name || user.business_name).toBe(was);
    }
  });

  test('an older form overwrites nothing that was changed in another tab, and brings no deleted ticks back', async ({ page }) => {
    await as(page, 'founder', 'dashboard', { facts: ['youth', 'township_or_rural'] });
    await page.goto('/settings');
    await page.getByRole('button', { name: 'Edit your profile' }).click();
    const editor = page.getByRole('dialog', { name: 'Your profile' });
    await expect(editor.getByRole('switch', { name: ONLY_FOR })).toBeChecked();
    const elsewhere = { facts: null, location: 'Durban, South Africa', goals: 'I moved. Now I need a new clinic to test with.' };
    expect((await page.request.put('/api/profile', { data: { first_name: 'Kgosi', profile: elsewhere } })).ok()).toBe(true);
    const sent = page.waitForRequest((r) => r.method() === 'PUT' && r.url().endsWith('/api/profile'));
    await editor.getByLabel('Startup or project name').fill('Clinic Line');
    await editor.getByRole('button', { name: 'Save changes' }).click();
    expect((await sent).postDataJSON()).toEqual({ profile: { organization: 'Clinic Line' } });
    await expect(toast(page)).toContainText('Saved.');
    const { user, profile } = await me(page);
    expect(profile).toMatchObject({ organization: 'Clinic Line', location: elsewhere.location, goals: elsewhere.goals });
    expect(profile).not.toHaveProperty('facts');
    expect(user.first_name).toBe('Kgosi');
  });

  test('a saved find that was removed comes back saved, also when Undo needs a second try', async ({ page }) => {
    await as(page, 'founder', 'dashboard');
    await page.goto('/');
    const title = await page.locator('.card-title a').nth(1).innerText(), find = card(page, title), undo = page.getByRole('button', { name: 'Undo' });
    await find.getByRole('button', { name: /^Save:/ }).click();
    await expect(find.getByRole('button', { name: /^Saved:/ })).toBeVisible();
    // The first try meets the page of a public network that wants a sign-in first.
    let tries = 0;
    await page.route(/\/restore$/, (route) => { tries += 1; return tries > 1 ? route.continue() : route.fulfill({ contentType: 'text/html', body: '<h1>Welcome to our free Wi-Fi</h1>' }); });
    await find.getByRole('button', { name: /^Not for me:/ }).click();
    await expect(find).toHaveCount(0);
    await undo.click();
    await expect(toast(page)).toContainText('We can’t reach Prospect right now. Check your connection and try again.');
    await expect(find).toHaveCount(0);
    await toast(page).getByRole('button', { name: 'Undo' }).click();
    for (const again of [() => {}, () => page.reload()]) {
      await again();
      await expect(find.getByRole('button', { name: /^Saved:/ })).toHaveAttribute('aria-pressed', 'true');
    }
    expect(tries).toBe(2);
  });

  test('a sign-out that works takes the message of the one that didn’t with it', async ({ page }) => {
    await as(page, 'founder', 'dashboard');
    await page.goto('/');
    await page.route('**/api/auth/logout', (route) => route.fulfill({ contentType: 'text/html', body: '<h1>Welcome to our free Wi-Fi</h1>' }), { times: 1 });
    await page.getByRole('button', { name: 'Settings and account' }).click();
    const signOut = page.getByRole('dialog').getByRole('button', { name: 'Sign out' });
    await signOut.click();
    await expect(toast(page)).toContainText('so you’re still signed in here');
    await signOut.click();
    await expect(h1(page)).toHaveText('Welcome back');
    await expect(page.locator('.toast')).toHaveCount(0);
  });

  test('when they have removed every find, that is what the page says', async ({ page }) => {
    await as(page, 'founder', 'dashboard', { cap: 2 });
    await page.goto('/');
    const cards = page.locator('.card'), state = page.locator('.state');
    await says(page.locator('.sheet'), 'These are the ones open right now that fit you well.');
    await cards.first().getByRole('button', { name: 'Not for me' }).click();
    await expect(cards).toHaveCount(1);
    await expect(page.getByText('than pad the page')).toHaveCount(0);
    await cards.first().getByRole('button', { name: 'Not for me' }).click();
    await says(state, 'You’ve removed all your finds', 'We’ll show fewer like them. Look again now, or change what you’re looking for first. Your “Who can help” and “Worth claiming” tabs don’t depend on deadlines, so start there.');
    await expect(page.locator('.hero-summary')).toHaveText('No finds left · updated 2 hours ago · we look again in 5 days');
    await page.reload();
    await says(state, 'No finds left on your page', 'You’ve removed the ones we found, or they’ve closed since.');
    await expect(state).not.toContainText('Nothing worth your time');
  });

  anyone('signing in leads where they were going, and a new link can be asked for while signed in', async ({ page }) => {
    for (const [extra, tab, name] of [[{ kind: 'individual', persona: 'retired' }, 'dates', 'Key dates'], [{}, 'trends', 'Market']]) {
      const mail = email('back'), password = 'correct horse battery';
      await seed(page, 'dashboard', { ...extra, email: mail, password });
      await page.goto('/forgot');
      await expect(h1(page)).toHaveText('Reset your password');
      await page.getByLabel('Email').fill(mail);
      const asked = [];
      page.on('request', (r) => { if (r.url().endsWith('/api/auth/forgot')) asked.push(r.method()); });
      await page.getByRole('button', { name: 'Send reset link' }).click();
      await expect(h1(page)).toHaveText('Check your inbox');
      await says(page.locator('.auth-sent'), 'Nothing after a few minutes? Send it again.');
      await page.getByRole('button', { name: 'Send it again' }).click();
      await expect(page.locator('.notice')).toHaveText('If there’s an account for that address, another link is on its way.');
      expect(asked).toEqual(['POST', 'POST']);
      for (const [path, there, address = path] of [['/saved', page.locator('.views').getByRole('button', { name: /^Saved/, pressed: true })], ['/settings', page.getByRole('dialog', { name: 'Settings' }), '/'], [`/?tab=${tab}`, page.getByRole('tab', { name, selected: true })]]) {
        await page.context().clearCookies();
        await page.goto(path);
        await expect(h1(page)).toHaveText('Welcome back');
        await page.getByLabel('Email').fill(mail);
        await page.getByLabel('Password', { exact: true }).fill(password);
        await page.getByRole('button', { name: 'Sign in' }).click();
        await expect(there).toBeVisible();
        expect(new URL(page.url()).pathname + new URL(page.url()).search).toBe(address);
      }
    }
  });
});

// 8.18: what must hold for the keyboard, a screen reader, large text and a small phone.
test.describe('for everyone', () => {
  test('the keyboard keeps its place when the page is drawn again', async ({ page, request }) => {
    test.skip(!(await isMock(request)), 'needs the mock');
    const tab = (name) => page.getByRole('tab', { name }), button = (name, exact = true) => page.getByRole('button', { name, exact });
    const press = async (target) => { await target.focus(); await page.keyboard.press('Enter'); };
    const second = page.locator('.card').nth(1);
    await as(page, 'founder', 'dashboard');
    await page.goto('/');

    await press(button('Grants & backers, 3'));
    await expect(page.locator('.card')).toHaveCount(3);
    await expect(button('Grants & backers, 3')).toBeFocused();
    await press(button('All, 12'));
    await expect(page.locator('.card')).toHaveCount(12);
    // A card that goes hands over to Undo, and gets the focus back when it returns.
    const [gone, next] = [await second.getAttribute('data-id'), await page.locator('.card').nth(2).getAttribute('data-id')];
    await press(second.getByRole('button', { name: 'Not for me' }));
    await expect(page.locator('.card')).toHaveCount(11);
    await expect(second).toHaveAttribute('data-id', next);
    await expect(button('Undo')).toBeFocused();
    await page.keyboard.press('Enter');
    await expect(second).toHaveAttribute('data-id', gone);
    await expect(second.getByRole('button', { name: /^Save:/ })).toBeFocused();
    await page.keyboard.press('Enter');
    await expect(second.getByRole('button', { name: /^Saved:/ })).toBeFocused();
    await press(page.locator('.views').getByRole('button', { name: /^Saved/ }));
    await expect(page.locator('.card')).toHaveCount(1);
    await press(page.locator('.card').getByRole('button', { name: /^Saved:/ }));
    await says(page.locator('.sheet'), 'Nothing saved yet');
    await expect(tab(/^Finds/)).toBeFocused();

    // A search: its button switches off, so the title gets the focus. Whoever reads a card then stays on it, in view.
    await page.goto('/');
    await press(button('Look again'));
    await expect(h1(page)).toBeFocused();
    const open = page.locator('.card').nth(2).getByRole('link', { name: /^Open the page/ }), reading = await open.getAttribute('aria-label');
    await open.focus();
    await expect(page.locator('.card')).toHaveCount(15, { timeout: 30_000 });
    await expect(page.getByRole('link', { name: reading, exact: true })).toBeFocused();
    await expect(page.getByRole('link', { name: reading, exact: true })).toBeInViewport();

    // A note that goes, a question that is answered, a guide that is checked again.
    await button('Steer').click();
    await page.getByLabel('What should we look for, or skip?').fill('More grants');
    await button('Add note').click();
    await press(button('Remove note: More grants'));
    await expect(button('Add note')).toBeFocused();
    await press(button('Choose which apply to you'));
    await expect(page.getByRole('switch', { name: ONLY_FOR })).toBeFocused();
    await press(button('Save changes'));
    await expect(page.getByText('We left out')).toHaveCount(0);
    // What opened the form has gone. The tab gets the focus, or the title when the form closes after the page is drawn.
    await expect(page.locator('#tab-opportunities:focus, #app h1:focus')).toHaveCount(1);
    await tab('Who can help').click();
    await press(button('Refresh guide'));
    await expect(tab('Who can help')).toBeFocused();
    await as(page, 'founder', 'guide_failed');
    await page.request.post('/__mock/next', { data: { guide: 'fail' } });
    await page.goto('/?tab=claims');
    await press(button('Try again'));
    await expect(tab('Worth claiming')).toBeFocused();
    await expect(page.locator('#announcer')).toHaveText('We couldn’t build your guide this time.', { timeout: 30_000 });

    // A first search that fails again: from its button to the title of each screen, and said once, politely.
    await as(page, 'founder', 'failed');
    await page.request.post('/__mock/next', { data: { discover: 'fail' } });
    await page.goto('/');
    await press(page.locator('.state').getByRole('button', { name: 'Try again' }));
    await expect(h1(page)).toHaveText('Looking for what’s open to you, Kagiso.');
    await expect(h1(page)).toBeFocused();
    await expect(page.locator('#announcer')).toHaveText('This search didn’t finish.', { timeout: 30_000 });
    await expect(h1(page)).toHaveText('Your finds, Kagiso');
    await expect(h1(page)).toBeFocused();
    await expect(page.getByRole('alert')).toHaveCount(0);
  });

  test('long names and large text: nothing is cut or runs off a small phone', async ({ page, request }) => {
    test.skip(!(await isMock(request)), 'needs the mock');
    test.slow();
    const organiser = 'Department of Small Business Development and Cooperative Governance, Northern Cape', value = 'Free for the first year, then half price for two more years.';
    expect(value).toHaveLength(60);
    const long = 'Nomathamsanqa';
    await page.setViewportSize(PHONE);
    await alter(page, '/api/me', (r) => {
      r.user.first_name = long;
      if (!r.guide) return;
      Object.assign(r.guide.claims[0], { value, title: 'Onderwysersondersteuningsprogram for teachers in small towns' });
      Object.assign(r.guide.people[0], { name: organiser, kind: 'Public fund for the whole of the Northern Cape' });
      for (const x of [r.guide.people[1], r.guide.claims[1], r.guide.dates[1]]) if (x) Object.assign(x, { name: word, title: word, summary: word, start: word, how: word, place: word });
    });
    const word = 'Donaudampfschifffahrtsgesellschaft'.repeat(12); // as wide as ten phones
    await alter(page, '/api/opportunities', (r) => { if (r.items[1]) Object.assign(r.items[1], { title: word, summary: word, why: word, action: word, value: word }); if (r.items[0]) Object.assign(r.items[0], { organization: organiser, value, location: 'Potchefstroom and Pietermaritzburg, South Africa', url: 'https://www.onderwysersondersteuning.northerncape.example/a' }); });
    const screens = [['review', '/', '.pf-form'], ['researching', '/', '.feed li'], ['loading', '/', '.feed li'], ['dashboard', '/', '.card'], ['dashboard', '/?tab=people', '.icard'], ['dashboard', '/?tab=claims', '.icard'],
      ['dashboard', '/?tab=dates', '.icard'], ['dashboard', '/settings', 'dialog'], ['failed', '/', '.state'], ['empty', '/', '.state'], ['guide_failed', '/?tab=people', '.state']];
    const size = (percent) => textSize(page, percent);
    const look = async (name) => {
      await size(130);
      expect.soft(await broken(page), `${name} at 130%`).toEqual([]);
      await size(200); // still readable: a few pixels sideways are fine, a cut word isn't
      expect.soft((await broken(page)).filter((b) => !(Number((/sideways by (\d+)/.exec(b) || [])[1]) <= 40) && !b.startsWith('off the side')), `${name} at 200%`).toEqual([]);
      await size(100);
    };
    await page.goto('/signup/me');
    await page.getByLabel(QUESTION).fill('x'.repeat(1600));
    await look('sign-up');
    await page.getByRole('button', { name: 'What we do with this' }).click();
    await look('the notice');
    let state = '';
    for (const [now, path, ready] of screens) {
      if (now !== state) await as(page, 'founder', state = now);
      await page.goto(path);
      await expect(page.locator(ready).first()).toBeVisible();
      await look(`${now} ${path}`);
    }
    await as(page, 'founder', 'dashboard', { facts: ['youth'] });
    await page.goto('/settings');
    await page.getByRole('button', { name: 'Edit your profile' }).click();
    await look('the editor');
  });

  anyone('large text on a small phone: nothing in the header or at the foot of a form lies over anything else', async ({ page, request }) => {
    anyone.skip(!(await isMock(request)), 'needs the mock');
    await page.emulateMedia({ reducedMotion: 'reduce' }); // the header slides in
    // Which of these lie over each other, by their lines of text, and what a finger on the button would hit instead of it.
    const over = () => page.evaluate(() => {
      const shown = (sel) => [...document.querySelectorAll(sel)].filter((e) => e.checkVisibility({ visibilityProperty: true }));
      const lines = (e) => { const r = document.createRange(); r.selectNodeContents(e); return [...r.getClientRects()].filter((x) => x.width > 1); };
      const parts = [['the bar', shown('.hero [role=progressbar]').map((e) => e.getBoundingClientRect())], ['the last line', shown('.stage-foot').flatMap(lines)], ['the credit', shown('.credit').flatMap(lines)], ['the button', shown('.hero .btn').map((e) => e.getBoundingClientRect())]];
      const out = [];
      for (const [i, [a, as]] of parts.entries()) for (const [b, bs] of parts.slice(i + 1)) if (as.some((x) => bs.some((y) => Math.min(x.right, y.right) - Math.max(x.left, y.left) > 1 && Math.min(x.bottom, y.bottom) - Math.max(x.top, y.top) > 1))) out.push(`${a} and ${b}`);
      for (const b of shown('.hero .btn')) {
        const r = b.getBoundingClientRect();
        for (const [x, y] of [[.1, .5], [.5, .1], [.5, .5], [.5, .9], [.9, .5]]) { const hit = document.elementFromPoint(r.left + r.width * x, r.top + r.height * y); if (hit && !b.contains(hit)) out.push(`${hit.className} takes the button's taps`); }
      }
      return out;
    });
    const photo = { kind: 'individual', persona: 'founder', photo: 'ready' }, sizes = [[360, 640], [320, 568]];
    for (const [extra, state, ready] of [[photo, 'loading', '.feed li'], [photo, 'dashboard', '.card'], [{ photo: 'ready' }, 'loading', '.feed li'], [{}, 'loading', '.feed li'], [{}, 'dashboard', '.card']]) {
      await seed(page, state, extra);
      await page.goto('/');
      await expect(page.locator(ready).first()).toBeVisible();
      if (extra.photo || state === 'dashboard') await expect(page.locator('.credit')).toBeVisible();
      for (const [width, height] of sizes) for (const percent of [130, 200]) {
        await page.setViewportSize({ width, height });
        await textSize(page, percent);
        expect.soft(await over(), `${extra.kind || 'business'} ${state} at ${width} px, ${percent}%`).toEqual([]);
      }
    }
    // The form: the button keeps its words, and an error is never behind it.
    const mail = `${'nomathamsanqa.'.repeat(4)}${email('long')}`;
    for (const [extra, go, field, wrong] of [[{ kind: 'individual', persona: 'founder' }, 'Looks right, start looking', 'Where are you based?', ''], [{ kind: 'individual', persona: 'founder' }, 'Looks right, start looking', 'Its website', 'https://not a site'], [{}, 'Looks right, start prospecting', 'Website', 'not a site']]) {
      await seed(page, 'review', { ...extra, email: `${field.length}${mail}` });
      await page.goto('/');
      await page.getByLabel(field).fill(wrong);
      await textSize(page, 200);
      const button = page.getByRole('button', { name: go });
      await expect(button).toBeVisible();
      expect(await button.evaluate((b) => { const t = b.firstElementChild.getBoundingClientRect(), r = b.getBoundingClientRect(); return t.left >= r.left && t.right <= r.right && t.top >= r.top && t.bottom <= r.bottom; }), go).toBe(true);
      if (!extra.kind) continue;
      await button.click();
      const error = page.locator('.field-error');
      await expect(error).toBeVisible();
      expect(await error.evaluate((e) => e.getBoundingClientRect().bottom <= document.querySelector('.pf-foot').getBoundingClientRect().top), 'the error is above the button').toBe(true);
      expect((await broken(page)).filter((b) => b.startsWith('scrolls')), 'the form').toEqual([]);
      await page.goto('/settings');
      await textSize(page, 200);
      const who = page.getByRole('dialog', { name: 'Settings' }).locator('.who');
      await expect(who).toContainText(mail);
      expect((await who.locator('.avatar').boundingBox()).width).toBe(46);
      expect((await broken(page)).filter((b) => b.startsWith('scrolls')), 'Settings').toEqual([]);
    }
  });

  test.describe('on a small touch phone', () => {
    test.use({ viewport: { width: 360, height: 640 }, hasTouch: true, isMobile: true });

    test('everything is big enough to tap, and the sticky button never covers what has the focus', async ({ page, request }) => {
      test.skip(!(await isMock(request)), 'needs the mock');
      // What can be tapped and is lower than 44 px. A link in a sentence is as high as its line, and that is fine.
      const small = () => settled(page).then(() => page.evaluate(() => [...document.querySelectorAll('.pf-form :is(input, textarea, button, summary), .auth-form :is(input, textarea, button), .tabs button, .chips button, .views button, .card :is(a, button), .state button, .intel-head button')]
        .filter((e) => !e.matches('.link, .card-title a, .tags-input') && e.checkVisibility() && getComputedStyle(e).visibility !== 'hidden')
        .map((e) => (e.closest('.pick, .switch, .check, .tags') && e.matches('input') ? e.closest('.pick, .switch, .check, .tags') : e))
        .filter((e) => e.getBoundingClientRect().height < 43.5).map((e) => `${e.className} “${(e.getAttribute('aria-label') || e.textContent || e.name).trim().slice(0, 30)}” ${Math.round(e.getBoundingClientRect().height)}`)));
      const tabThrough = async (last) => {
        const covered = [];
        for (let i = 0; i < 120; i++) {
          await page.keyboard.press('Tab');
          const now = await page.evaluate(() => {
            const a = document.activeElement, foot = document.querySelector('.pf-foot'), at = (a.closest('.pick') || a).getBoundingClientRect(), f = foot.getBoundingClientRect();
            return { text: (a.getAttribute('aria-label') || a.textContent || a.name || '').trim().slice(0, 40), covered: !foot.contains(a) && at.bottom > f.top + 1 && at.top < f.bottom, out: at.bottom < 0 || at.top > innerHeight };
          });
          if (now.covered || now.out) covered.push(now.text);
          if (now.text === last) return covered;
        }
        throw new Error(`never reached ${last}`);
      };
      await page.goto('/signup/me');
      expect(await small()).toEqual([]);
      await as(page, 'founder', 'review');
      await page.goto('/');
      await page.locator('[name=facts_on]').tap();
      expect(await small()).toEqual([]);
      await h1(page).focus();
      expect(await tabThrough('Looks right, start looking')).toEqual([]);
      await as(page, 'founder', 'dashboard', { facts: ['youth'] });
      for (const path of ['/', '/?tab=people']) {
        await page.goto(path);
        await expect(page.getByRole('tab', { selected: true })).toBeVisible();
        await expect(page.locator('.card, .icard').first()).toBeVisible();
        expect(await small(), path).toEqual([]);
      }
      await page.goto('/settings');
      await page.getByRole('button', { name: 'Edit your profile' }).tap();
      expect(await small()).toEqual([]);
      expect(await tabThrough('Save changes')).toEqual([]);
    });
  });

  test('with reduced motion the board only changes words, and names no long town', async ({ page, request }) => {
    test.skip(!(await isMock(request)), 'needs the mock');
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await page.addInitScript(() => {
      window.moved = 0;
      const { animate } = Element.prototype;
      Element.prototype.animate = function (...a) { window.moved++; return animate.apply(this, a); };
      document.startViewTransition = () => { window.moved++; throw new Error('no page transition'); };
    });
    await page.clock.install();
    const word = async () => (await page.locator('.board .cell .top').allTextContents()).join('').trim();
    const cycle = async (n) => { const seen = []; for (let i = 0; i < n; i++) { seen.push(await word()); await page.clock.runFor(2400); } return seen; };
    for (const [persona, state, words] of [
      ['founder', 'researching', ['KAGISO', 'YOUR WORDS', 'YOUR LINKS', 'YOUR PLANS']],
      ['retired', 'researching', ['SAROJ', 'YOUR WORDS', 'YOUR PLANS']],
      ['founder', 'loading', ['GRANTS', 'PROGRAMMES', 'FREE TOOLS', 'RANDBURG', 'OPEN NOW']],
      ['retired', 'loading', ['CLAIMS', 'BURSARIES', 'HEALTH', 'HOME', 'COMMUNITY', 'OPEN NOW']],
    ]) {
      await as(page, persona, state);
      await page.goto('/');
      await expect(page.locator('.board')).toBeVisible();
      expect(await cycle(words.length), `${persona} ${state}`).toEqual(words);
    }
    // One character to a cell would take these apart, so the board leaves them out.
    let called = '';
    await alter(page, '/api/me', (r) => { r.user.first_name = called; });
    for (const [name, words] of [['Zoë 👩🏽‍🚀', ['ZOË', 'YOUR WORDS']], ['محمد', ['YOUR WORDS', 'YOUR LINKS']]]) {
      called = name;
      await as(page, 'founder', 'researching');
      await page.goto('/');
      await expect(h1(page)).toHaveText(`Getting to know you, ${name}.`);
      expect(await cycle(2), name).toEqual(words);
    }
    called = 'Kagiso';
    await as(page, 'founder', 'dashboard');
    await page.goto('/');
    await page.getByRole('button', { name: 'Grants & backers, 3' }).click();
    await expect(page.locator('.card')).toHaveCount(3);
    await page.locator('.views').getByRole('button', { name: /^Saved/ }).click();
    await says(page.locator('.sheet'), 'Nothing saved yet');
    expect(await page.evaluate(() => window.moved)).toBe(0);
  });
});

test('what the API answers a person, from sign-up to a download', async ({ page }) => {
  const call = async (method, path, data) => { const r = await page.request.fetch(path, { method, ...(data ? { data } : {}) }); return { status: r.status(), headers: r.headers(), body: await r.json().catch(() => null) }; };
  const refused = async (body, field, message) => { const r = await call('PUT', '/api/profile', body); expect(r.status).toBe(422); expect(r.body.error).toMatchObject({ field, message }); };
  const mail = email('api');
  const signup = await call('POST', '/api/auth/signup', { kind: 'individual', first_name: 'Thandeka Zinhle', about: SAROJ.about, email: mail, password: 'correct horse battery' });
  expect(signup.status).toBe(201);
  expect(signup.body.user).toEqual({ id: expect.any(Number), kind: 'individual', email: mail, first_name: 'Thandeka Zinhle', created_at: expect.any(Number), onboarding: 'researching' });
  // Nothing is saved over a draft that is still being made. (Without a place it would be refused after that, too.)
  const early = await call('PUT', '/api/profile', { profile: { location: '' } });
  if (early.status !== 422) expect(early).toMatchObject({ status: 409, body: { error: { message: 'We\'re still reading what you gave us. This usually takes under a minute.' } } });
  // What belongs to a business isn't there, and that is all it says.
  for (const [method, path] of [['PUT', '/api/account'], ['POST', '/api/intel/refresh'], ['GET', '/api/settings/ai'], ['GET', '/api/connectors']]) {
    const r = await call(method, path, method === 'GET' ? undefined : {});
    expect(r.status, path).toBe(404);
    expect(JSON.stringify(r.body), path).not.toMatch(/person|individual|business/i);
  }
  await expect.poll(async () => (await me(page)).user.onboarding, { timeout: 60_000 }).toBe('review');
  const first = await me(page);
  expect(Object.keys(first).sort()).toEqual(['guide', 'last_run', 'left_out', 'profile', 'run', 'settings', 'theme', 'user']);
  expect(first).toMatchObject({ guide: null, left_out: 0, settings: { email_digest: false }, profile: { goals: SAROJ.about, location: '' } });
  expect(first.profile).not.toHaveProperty('facts');
  const soon = await call('POST', '/api/guide/refresh', {});
  expect(soon.status).toBe(409);
  expect(soon.body.error.message).toBe('Check your profile first, then we\'ll build your guide.');

  const place = { location: 'Durban, South Africa' };
  await refused({ first_name: 'Thandeka 2', profile: place }, 'first_name', 'Just your first name: up to 40 characters, no numbers, dots or web addresses.');
  await refused({ profile: { location: ' ' } }, 'location', 'Add your town or city and country, so we only show what\'s open to you there.');
  await refused({ profile: { ...place, goals: 'x'.repeat(1600) } }, 'goals', 'That\'s 600 characters over. Keep the main points.');
  await refused({ profile: { ...place, headline: '', stage: '', industry: '', goals: '', avoid: '', seeking: [], interests: [], skills: [], languages: [] } }, 'headline', 'We need a little more to go on. Fill in "Who are you, in a line?" or tick something under "What would help?".');
  // A key that is missing keeps its value; `facts` tells off (null), on and empty, and on apart. A kind is ignored.
  const saved = await call('PUT', '/api/profile', { first_name: 'Thandeka', kind: 'business', profile: { ...place, kind: 'business', facts: [] } });
  expect(saved.status).toBe(200);
  expect(saved.body).toMatchObject({ user: { first_name: 'Thandeka', kind: 'individual', onboarding: 'ready' }, profile: { ...place, facts: [], goals: SAROJ.about }, run: { kind: 'discover' } });
  expect((await call('PUT', '/api/profile', { profile: { avoid: 'Nothing far from home' } })).body.profile.facts).toEqual([]);
  expect((await call('PUT', '/api/profile', { profile: { facts: null } })).body.profile).not.toHaveProperty('facts');

  await expect.poll(async () => (await me(page)).run, { timeout: 60_000 }).toBeNull();
  const { items } = (await call('GET', '/api/opportunities')).body;
  expect(items.length).toBeGreaterThan(0);
  for (const it of items) { expect(it).not.toHaveProperty('only_for'); expect(it.site_icon).toBe(''); }
  expect((await me(page)).guide).toMatchObject({ updated_at: expect.any(Number), people: expect.any(Array), claims: expect.any(Array), dates: expect.any(Array) });
  const mine = await call('GET', '/api/account/export');
  expect(mine.status).toBe(200);
  expect(mine.headers).toMatchObject({ 'content-type': expect.stringContaining('application/json'), 'content-disposition': 'attachment; filename="prospect-my-data.json"', 'cache-control': 'no-store' });
  expect(Object.keys(mine.body).sort()).toEqual(['account', 'consent', 'emails', 'exported_at', 'finds', 'guide', 'notes', 'page', 'profile', 'searches', 'settings']);
  expect(mine.body).toMatchObject({ account: { email: mail, first_name: 'Thandeka' }, profile: { location: 'Durban, South Africa' },
    consent: { notice: 1, signup_at: expect.any(String), facts_at: expect.any(String), facts_notice: 1, facts_off_at: expect.any(String) } });
  expect(mine.body.finds.length).toBeGreaterThanOrEqual(items.length);
  expect(JSON.stringify(mine.body)).not.toMatch(/"[^"]*(password|token|session)[^"]*":/i);

  // And a business hears nothing about guides or downloads.
  expect((await call('POST', '/api/auth/logout', {})).status).toBeLessThan(300);
  await signUp(page);
  await expect(h1(page)).toHaveText(/Getting to know|Does this look right/);
  for (const [method, path] of [['POST', '/api/guide/refresh'], ['GET', '/api/account/export']]) expect((await call(method, path, method === 'GET' ? undefined : {})).status, path).toBe(404);
  expect((await me(page)).user).not.toHaveProperty('kind');
});
