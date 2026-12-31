import assert from 'node:assert/strict';
import test from 'node:test';
import { decisionPairs, reviewDraft } from '../src/lib/series-comparison.ts';
import { briefUpdates, reviewedUpdate } from '../src/lib/brief-updates.ts';

function recaps(first, second) {
  return {
    items: [first, second].map((text, i) => ({
      key: 'k' + i, heading: 'Decisions', text, sources: ['m' + i],
    })),
    approved: { sourceIds: ['m0'], labels: { k0: 'current' } },
  };
}

test('revised claims retain both cited statements until the reviewer accepts a change', () => {
  for (const data of [
    recaps('Pilot covers two teams [T3].', 'Pilot covers 5 teams [T11].'),
    recaps('试点覆盖两个团队 [T7]。', '试点覆盖5个团队 [T12]。'),
    recaps('Keep the 30-day limit [T3]', 'Keep the ninety-day limit [T4]'),
    recaps('日志保留三十天 [T4]', '日志保留90天 [T3]'),
    recaps('Ship the pilot on March 5 [T3]', 'Ship the pilot on Mar 12 [T7]'),
    recaps('Ship on 5 March 2027 [T2]', 'Ship on 2027-03-12 [T8]'),
    recaps('试点上线日期为3月5日 [T4]', '试点上线日期为3月12号 [T9]'),
    recaps('周五交付试点 [T4]', '星期二交付试点 [T8]'),
    recaps('Release on Wednesday', 'Release on Friday'),
    recaps('Ship by 2027-02-01 [T8].', 'Ship by 2027-02-12 [T4].'),
    recaps('Budget $50k [T3]', 'Budget $60,000 [T2]'),
    recaps('试点预算 5万元 [T8]。', '试点预算 60,000元 [T9]。'),
  ]) {
    const original = structuredClone(data);
    for (const suggestion of [undefined, ['current', 'current']]) {
      const { labels } = reviewDraft(data, suggestion);
      assert.deepEqual(labels, { k0: 'conflicting', k1: 'conflicting' }, data.items[0].text);
      assert.deepEqual(decisionPairs(data, labels, {}), [original.items]);
      const changes = briefUpdates(data, labels, {}).flat();
      assert.deepEqual(changes, original.items);
      const skipped = reviewedUpdate(data, labels, {}, new Set(changes.map(item => item.key)));
      assert.deepEqual(skipped.labels, { k0: 'current', k1: 'check' });
      assert.deepEqual(data, original);
    }
  }
});

test('equivalent values and separate contexts do not trigger a dispute', () => {
  const single = recaps('Allow two teams [T3]', 'Allow five teams [T4]');
  single.items[1].sources = ['m0'];
  for (const data of [
    single,
    recaps('Pilot covers two teams [T3]', 'Pilot covers 2 teams [T5]'),
    recaps('日志保留十天 [T3]', '日志保留10天 [T5]'),
    recaps('Budget $50k [T3]', 'Budget $50,000 [T2]'),
    recaps('试点预算 1.25万元 [T1]', '试点预算 12500元 [T11]'),
    recaps('Ship on March 5th, 2027', 'Ship on 2027-03-05'),
    recaps('Ship on Mar. 5', 'Ship on 5 March'),
    recaps('上线日期为3月5号', '上线日期为03月05日'),
    recaps('周日交付', '星期天交付'),
    recaps('Ship on March 5', 'Ship on March 12, 2027'),
    recaps('Release on Friday', 'Review on Wednesday'),
    recaps('Budget USD 50k [T2]', 'Budget EUR 60k [T4]'),
    recaps('Model A20 teams [T3]', 'Model A30 teams [T8]'),
    recaps('Orbit covers two teams [T2]', 'Gem covers five teams [T4]'),
  ]) {
    assert.deepEqual(reviewDraft(data).labels, { k0: 'current', k1: 'current' }, data.items[0].text);
  }
});

test('an unchecked dispute retains the prior date and an approved one links both alternatives', () => {
  const data = recaps('Ship on March 5 [T3]', 'Ship on March 12 [T7]');
  data.items.push({key:'k2',text:'Prepare samples',heading:'Actions',sources:['m1']});
  const original = structuredClone(data);
  const {labels, comparisons} = reviewDraft(data);
  assert.deepEqual(briefUpdates(data, labels, comparisons), [data.items.slice(0,2), data.items.slice(2)]);
  const skipped = reviewedUpdate(data, labels, comparisons, new Set(['k0','k1']));
  assert.deepEqual(skipped.labels, {k0:'current', k1:'check', k2:'open'});
  assert.deepEqual(skipped.comparisons, {});
  const accepted = reviewedUpdate(data, labels, comparisons, new Set());
  assert.deepEqual(accepted.comparisons, {k1:{primary:'k0',mode:'disputed'}});
  assert.deepEqual(data, original);
  const kept = {k1:{primary:'k0',mode:'separate'}};
  assert.deepEqual(reviewDraft(data, ['current','current','open'], kept).comparisons, kept);
});
