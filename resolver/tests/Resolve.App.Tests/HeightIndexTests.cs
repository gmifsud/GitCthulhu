using Resolve.App.Diff;

namespace Resolve.App.Tests;

public class HeightIndexTests
{
    [Fact]
    public void TopOfSumsHeights()
    {
        var index = new HeightIndex(5, 10);
        index.Set(1, 30);
        index.Set(3, 25);

        Assert.Equal([0, 10, 40, 50, 75, 85], Enumerable.Range(0, 6).Select(index.TopOf));
        Assert.Equal(85, index.Total);
        Assert.Equal(30, index.HeightOf(1));
    }

    [Fact]
    public void RowAtFindsTheRow()
    {
        var index = new HeightIndex(4, 10);
        index.Set(2, 50);

        // Rows 0..3 span [0,10) [10,20) [20,70) [70,80).
        Assert.Equal(0, index.RowAt(-5));
        Assert.Equal(0, index.RowAt(0));
        Assert.Equal(0, index.RowAt(9.5));
        Assert.Equal(1, index.RowAt(10));
        Assert.Equal(2, index.RowAt(20));
        Assert.Equal(2, index.RowAt(69));
        Assert.Equal(3, index.RowAt(70));
        Assert.Equal(4, index.RowAt(80));
        Assert.Equal(4, index.RowAt(1_000));
        Assert.Equal(0, new HeightIndex(0, 10).RowAt(5));
    }

    [Fact]
    public void SetChangesLaterTops()
    {
        var index = new HeightIndex(1_000, 16);
        Assert.Equal(500 * 16, index.TopOf(500));

        index.Set(10, 64);
        Assert.Equal(10 * 16, index.TopOf(10));
        Assert.Equal((500 * 16) + 48, index.TopOf(500));
        Assert.Equal(500, index.RowAt(index.TopOf(500)));

        index.Set(10, 16);
        Assert.Equal(500 * 16, index.TopOf(500));
        Assert.Equal(1_000 * 16, index.Total);
    }

    [Fact]
    public void BuildingIsLinearAndEachCallLogarithmic()
    {
        const int Rows = 1_000_000;
        var index = new HeightIndex(Rows, 16);

        // One step per row to build: not a Set per row, which would take O(n log n).
        Assert.Equal(Rows, index.Steps);
        Assert.Equal(16_000_000, index.Total);

        var bound = (int)Math.Log2(Rows) + 1;
        foreach (var row in new[] { 0, 1, 12_345, Rows / 2, Rows - 1 })
        {
            var before = index.Steps;
            index.Set(row, 40);
            Assert.InRange(index.Steps - before, 0, bound);

            before = index.Steps;
            var top = index.TopOf(row);
            Assert.InRange(index.Steps - before, 0, bound);

            before = index.Steps;
            Assert.Equal(row, index.RowAt(top));
            Assert.InRange(index.Steps - before, 1, bound);
        }

        Assert.Equal(16_000_000 + (5 * 24), index.Total);
        Assert.Equal(Rows - 1, index.RowAt(index.Total - 1));
    }
}
