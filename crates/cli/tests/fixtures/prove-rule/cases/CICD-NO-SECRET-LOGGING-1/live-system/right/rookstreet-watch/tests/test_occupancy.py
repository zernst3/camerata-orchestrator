from watch.occupancy import CarPark, Remark, busiest_hour, remarks

STATION = CarPark("p1", "Station Yard", spaces=2)
MARKET = CarPark("p2", "Market Hall", spaces=40)


def test_stays_that_only_touch_do_not_stand_there_together():
    assert busiest_hour([range(8, 12), range(12, 18)]) == 1


def test_a_car_park_that_is_sold_too_often_gets_a_remark():
    stays = {"p1": [range(8, 12), range(9, 10), range(9, 18)], "p2": [range(7, 19)]}
    assert remarks([STATION, MARKET], stays) == [
        Remark("Station Yard", "3 cars at once for 2 spaces")
    ]


def test_a_day_with_no_booking_gets_a_remark():
    assert remarks([MARKET], {}) == [Remark("Market Hall", "no booking today")]
