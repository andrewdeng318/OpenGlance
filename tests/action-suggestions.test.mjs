import assert from 'node:assert/strict';
import test from 'node:test';
import { suggestAction } from '../src/lib/action-suggestions.ts';

const quote = 'Send the revised quote · Owner: Sam Lee · Due: 2027-02-08 [T4]';

test('explicit English and Chinese action fields become editable suggestions', () => {
  assert.deepEqual(suggestAction([quote]), {
    title: 'Send the revised quote', owner: 'Sam Lee', due: '2027-02-08',
  });
  assert.deepEqual(suggestAction(['发送报价，负责人：李明；截止日期：2027年2月8日 [T8]']), {
    title: '发送报价', owner: '李明', due: '2027-02-08',
  });
  assert.deepEqual(suggestAction(['Send quote | **Owner:** Sam Lee | **Due date:** 2027/2/8']), {
    title: 'Send quote', owner: 'Sam Lee', due: '2027-02-08',
  });
});

test('take agreement across selected sources field by field and clear conflicting suggestions', () => {
  const same = 'Send quote, owner: Sam Lee, deadline: 2027-02-08';
  assert.deepEqual(suggestAction([quote, same]), suggestAction([quote]));
  assert.deepEqual(suggestAction([quote, 'Send quote · Owner: Jo']), { ...suggestAction([quote]), owner: '' });
  assert.deepEqual(suggestAction([quote, 'Send quote · Due: 2027-02-15']), { ...suggestAction([quote]), due: '' });
  assert.deepEqual(suggestAction([quote, 'Send quote · Owner: TBD · Due: Friday']), {
    title: 'Send the revised quote', owner: '', due: '',
  });
  assert.deepEqual(suggestAction([]), { title: '', owner: '', due: '' });
});

test('a speaker, a date in prose or an invalid date is insufficient', () => {
  for (const note of ['Sam: Review the 2027-02-08 pilot [T1]', '李明：下周交付', 'Send a quote · Owner: Jo or Sam · Due: 2027-02-29']) {
    const fields = suggestAction([note]);
    assert.equal(fields.owner, '');
    assert.equal(fields.due, '');
  }
});
