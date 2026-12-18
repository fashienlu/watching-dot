import assert from 'node:assert/strict';
import {matchingRaster,previewPoint} from './src/flip-preview-geometry.mjs';
for(const [w,h] of [[612,1456],[1224,2912]]){
 const r={left:400,top:30,width:336,height:800};
 assert.deepEqual(previewPoint(r,r.left,r.top,w,h),[0,0]);
 assert.deepEqual(previewPoint(r,400+r.width/2,430,w,h),[w/2,h/2]);
 assert.deepEqual(previewPoint(r,r.left+r.width-.01,r.top+r.height-.01,w,h),[w-1,h-1]);
 for(const [x,y] of [[399,430],[850,430],[500,29],[500,830],[NaN,360]])assert.equal(previewPoint(r,x,y,w,h),null);
 assert.equal(matchingRaster(153,364,w,h),true);
 assert.equal(matchingRaster(720,1280,w,h),false);
}
assert.equal(previewPoint({left:0,top:0,width:0,height:1},0,0,612,1456),null);
console.log('PASS: valid edges, aspect, bars/overflow, incorrect raster, and both display geometries');